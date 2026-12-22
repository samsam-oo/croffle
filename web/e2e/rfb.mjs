/**
 * Loopback mock VNC server for the end-to-end demo (web/e2e/demo.mjs).
 *
 * It speaks just enough RFB 3.8 for the noVNC viewer: the version greeting,
 * security type None, ServerInit for a small framebuffer, and one raw
 * FramebufferUpdate in a single known colour per non-incremental update
 * request. Client messages are parsed by type and counted, so the demo can
 * tell whether pointer and key input reached the "screen". It never touches
 * a real display, listens only on 127.0.0.1 with a random port, and fails
 * the connection on anything it does not understand.
 */
import net from "node:net";

/** Framebuffer size announced in ServerInit. */
export const WIDTH = 64;
export const HEIGHT = 48;
/** The single colour every framebuffer update is painted with. */
export const FRAME_COLOR = Object.freeze({
  red: 0x2a,
  green: 0x9d,
  blue: 0x8f,
});

const VERSION = "RFB 003.008\n";
const SECURITY_NONE = 1;
const NAME = "croffle e2e mock screen";
/** Largest ClientCutText payload accepted before the connection fails. */
const MAX_CUT_TEXT = 65536;

/**
 * @typedef {{ bpp: number, bigEndian: boolean, redMax: number, greenMax: number, blueMax: number, redShift: number, greenShift: number, blueShift: number }} PixelFormat
 * @typedef {{ connections: number, open: number, frames: number, pointerEvents: number, pointerPresses: number, keyEvents: number, failure: string | null }} RfbStats
 */

/** Pixel format announced in ServerInit: 32 bpp, depth 24, true colour. */
const SERVER_FORMAT = Object.freeze({
  bpp: 32,
  bigEndian: false,
  redMax: 255,
  greenMax: 255,
  blueMax: 255,
  redShift: 16,
  greenShift: 8,
  blueShift: 0,
});

/**
 * Starts the server on a random loopback port.
 * @returns {Promise<{ port: number, stats: RfbStats, close: () => Promise<void> }>}
 */
export async function startMockRfb() {
  /** @type {RfbStats} */
  const stats = {
    connections: 0,
    open: 0,
    frames: 0,
    pointerEvents: 0,
    pointerPresses: 0,
    keyEvents: 0,
    failure: null,
  };
  /** @type {Set<net.Socket>} */
  const sockets = new Set();
  const server = net.createServer((socket) => {
    sockets.add(socket);
    stats.open = sockets.size;
    socket.on("close", () => {
      sockets.delete(socket);
      stats.open = sockets.size;
    });
    serve(socket, stats);
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen({ host: "127.0.0.1", port: 0, exclusive: true }, () => {
      server.off("error", reject);
      resolve(undefined);
    });
  });
  const address = server.address();
  if (address === null || typeof address === "string") {
    server.close();
    throw new Error("mock RFB server has no TCP address");
  }
  return {
    port: address.port,
    stats,
    close: () =>
      new Promise((resolve) => {
        for (const socket of sockets) {
          socket.destroy();
        }
        server.close(() => resolve());
      }),
  };
}

/**
 * Runs the handshake and message loop of one viewer connection.
 * @param {net.Socket} socket
 * @param {RfbStats} stats
 */
function serve(socket, stats) {
  stats.connections += 1;
  socket.setNoDelay(true);
  let phase = "version";
  /** @type {PixelFormat} */
  let format = SERVER_FORMAT;
  let buffer = Buffer.alloc(0);

  /**
   * Handles the next complete message at the start of `buffer`.
   * @returns {number} bytes consumed, 0 when more input is needed
   */
  const step = () => {
    switch (phase) {
      case "version": {
        if (buffer.length < VERSION.length) {
          return 0;
        }
        if (buffer.toString("latin1", 0, VERSION.length) !== VERSION) {
          throw new Error("viewer did not answer with RFB 3.8");
        }
        socket.write(Buffer.from([1, SECURITY_NONE]));
        phase = "security";
        return VERSION.length;
      }
      case "security": {
        if (buffer.length < 1) {
          return 0;
        }
        if (buffer[0] !== SECURITY_NONE) {
          throw new Error("viewer chose an unoffered security type");
        }
        socket.write(u32(0));
        phase = "init";
        return 1;
      }
      case "init": {
        if (buffer.length < 1) {
          return 0;
        }
        socket.write(serverInit());
        phase = "normal";
        return 1;
      }
      default:
        return clientMessage();
    }
  };

  /** @returns {number} */
  const clientMessage = () => {
    const type = buffer[0];
    switch (type) {
      case 0: {
        // SetPixelFormat
        if (buffer.length < 20) {
          return 0;
        }
        format = pixelFormat(buffer.subarray(4, 20));
        return 20;
      }
      case 2: {
        // SetEncodings
        if (buffer.length < 4) {
          return 0;
        }
        const length = 4 + 4 * buffer.readUInt16BE(2);
        return buffer.length < length ? 0 : length;
      }
      case 3: {
        // FramebufferUpdateRequest
        if (buffer.length < 10) {
          return 0;
        }
        if (buffer[1] === 0) {
          socket.write(frame(format));
          stats.frames += 1;
        }
        return 10;
      }
      case 4: {
        // KeyEvent
        if (buffer.length < 8) {
          return 0;
        }
        stats.keyEvents += 1;
        return 8;
      }
      case 5: {
        // PointerEvent
        if (buffer.length < 6) {
          return 0;
        }
        stats.pointerEvents += 1;
        if ((buffer.readUInt8(1) & 1) !== 0) {
          stats.pointerPresses += 1;
        }
        return 6;
      }
      case 6: {
        // ClientCutText
        if (buffer.length < 8) {
          return 0;
        }
        const size = buffer.readUInt32BE(4);
        if (size > MAX_CUT_TEXT) {
          throw new Error("viewer sent oversized cut text");
        }
        return buffer.length < 8 + size ? 0 : 8 + size;
      }
      case undefined:
        return 0;
      default:
        throw new Error(`viewer sent unsupported message type ${String(type)}`);
    }
  };

  socket.on("data", (chunk) => {
    buffer = Buffer.concat([buffer, chunk]);
    try {
      for (let used = step(); used > 0; used = step()) {
        buffer = buffer.subarray(used);
      }
    } catch (error) {
      stats.failure = error instanceof Error ? error.message : String(error);
      socket.destroy();
    }
  });
  // A viewer that goes away resets the connection; that ends this session
  // and is not a protocol failure.
  socket.on("error", () => socket.destroy());
  socket.write(VERSION, "latin1");
}

/** @param {number} value */
function u32(value) {
  const bytes = Buffer.alloc(4);
  bytes.writeUInt32BE(value);
  return bytes;
}

function serverInit() {
  const name = Buffer.from(NAME, "utf8");
  const head = Buffer.alloc(24);
  head.writeUInt16BE(WIDTH, 0);
  head.writeUInt16BE(HEIGHT, 2);
  head.writeUInt8(32, 4); // bits per pixel
  head.writeUInt8(24, 5); // depth
  head.writeUInt8(0, 6); // little-endian
  head.writeUInt8(1, 7); // true colour
  head.writeUInt16BE(SERVER_FORMAT.redMax, 8);
  head.writeUInt16BE(SERVER_FORMAT.greenMax, 10);
  head.writeUInt16BE(SERVER_FORMAT.blueMax, 12);
  head.writeUInt8(SERVER_FORMAT.redShift, 14);
  head.writeUInt8(SERVER_FORMAT.greenShift, 15);
  head.writeUInt8(SERVER_FORMAT.blueShift, 16);
  head.writeUInt32BE(name.length, 20);
  return Buffer.concat([head, name]);
}

/**
 * Parses the 16-byte PIXEL_FORMAT of SetPixelFormat. Only 32 bpp true colour
 * is supported, which is what noVNC requests at depth 24.
 * @param {Buffer} bytes
 * @returns {PixelFormat}
 */
function pixelFormat(bytes) {
  const bpp = bytes.readUInt8(0);
  if (bpp !== 32 || bytes.readUInt8(3) !== 1) {
    throw new Error("viewer asked for an unsupported pixel format");
  }
  return {
    bpp,
    bigEndian: bytes.readUInt8(2) !== 0,
    redMax: bytes.readUInt16BE(4),
    greenMax: bytes.readUInt16BE(6),
    blueMax: bytes.readUInt16BE(8),
    redShift: bytes.readUInt8(10),
    greenShift: bytes.readUInt8(11),
    blueShift: bytes.readUInt8(12),
  };
}

/**
 * One FramebufferUpdate covering the whole screen in FRAME_COLOR, raw
 * encoding, in the viewer's pixel format.
 * @param {PixelFormat} format
 */
function frame(format) {
  const scale = (/** @type {number} */ value, /** @type {number} */ max) =>
    Math.round((value * max) / 255);
  const pixel =
    ((scale(FRAME_COLOR.red, format.redMax) << format.redShift) |
      (scale(FRAME_COLOR.green, format.greenMax) << format.greenShift) |
      (scale(FRAME_COLOR.blue, format.blueMax) << format.blueShift)) >>>
    0;
  const head = Buffer.alloc(16);
  head.writeUInt8(0, 0); // FramebufferUpdate
  head.writeUInt16BE(1, 2); // one rectangle
  head.writeUInt16BE(0, 4); // x
  head.writeUInt16BE(0, 6); // y
  head.writeUInt16BE(WIDTH, 8);
  head.writeUInt16BE(HEIGHT, 10);
  head.writeInt32BE(0, 12); // raw encoding
  const pixels = Buffer.alloc(WIDTH * HEIGHT * 4);
  for (let offset = 0; offset < pixels.length; offset += 4) {
    if (format.bigEndian) {
      pixels.writeUInt32BE(pixel, offset);
    } else {
      pixels.writeUInt32LE(pixel, offset);
    }
  }
  return Buffer.concat([head, pixels]);
}
