/**
 * The texts of the app's own pages: Korean if the system's language is
 * Korean, else English. The English text names the Korean one.
 */

const KOREAN = {
  // The setup page. `*` surrounds what is bold.
  "Croffle couldn’t start": "Croffle을 시작하지 못했어요",
  "If it keeps failing, repair Microsoft Edge WebView2 Runtime in Windows Settings → Apps.":
    "계속 시작되지 않으면 Windows 설정 → 앱에서 Microsoft Edge WebView2 Runtime을 복구해 주세요.",
  "Try again": "다시 시도",
  "for Windows": "Windows용",
  "Server address": "서버 주소",
  "Paste link": "링크 붙여넣기",
  Connect: "연결",
  "Scan QR code": "QR 코드 스캔",
  "Need a pairing link?": "연결 링크가 필요한가요?",
  "On a paired device, choose Pair another device.":
    "연결된 기기에서 *다른 기기 연결*을 눌러 주세요.",
  "On your paired device, choose Pair another device.":
    "연결된 기기에서 *다른 기기 연결*을 눌러 주세요.",
  "Camera preview": "카메라 미리보기",
  "Use a photo": "사진 사용",
  Cancel: "취소",

  "Connect to your server": "서버에 연결",
  "Change server": "서버 변경",
  "Couldn’t connect": "연결하지 못했어요",
  "Couldn’t pair": "기기를 연결하지 못했어요",
  "Scan a QR code or paste a pairing link for {name}.":
    "{name} 서버의 QR 코드를 스캔하거나 연결 링크를 붙여넣어 주세요.",
  "Scan a new QR code or paste a new link for {name}.":
    "{name} 서버의 새 QR 코드를 스캔하거나 새 링크를 붙여넣어 주세요.",
  "Pairs with {name}": "기기를 연결할 서버: {name}",
  "Connects to {name}": "접속할 주소: {name}",
  // The end of a long name is cut off.
  "Back to {name}": "돌아가기: {name}",
  "Connecting…": "연결 중…",
  "Connecting to {name}…": "{name}에 연결 중…",
  "Camera unavailable. Use a photo or cancel to paste a link.":
    "카메라를 쓸 수 없어요. 사진을 쓰거나, 취소하고 링크를 붙여넣어 주세요.",
  "Camera access denied. Allow it in Settings or use a photo.":
    "카메라 접근이 거부됐어요. 설정에서 허용하거나 사진을 써 주세요.",
  "Reading QR code…": "QR 코드 읽는 중…",

  "That isn’t a device pairing code. Scan the code from Pair another device.":
    "기기 연결 코드가 아니에요. ‘다른 기기 연결’에 나온 코드를 스캔해 주세요.",
  "Couldn’t read a QR code. Try a clearer photo or paste the link.":
    "QR 코드를 읽지 못했어요. 더 선명한 사진을 쓰거나 링크를 붙여넣어 주세요.",
  "Copy the full link, including #pair=. For an address alone, use Ctrl+V.":
    "#pair=를 포함한 링크 전체를 복사해 주세요. 주소만 넣으려면 Ctrl+V를 눌러 주세요.",
  "Couldn’t read the clipboard. Press Ctrl+V in Server address.":
    "클립보드를 읽지 못했어요. 서버 주소 칸에서 Ctrl+V를 눌러 주세요.",
  "Paste a pairing link or enter an address.":
    "연결 링크를 붙여넣거나 주소를 입력해 주세요.",
  "Enter an address like https://engine.example.com.":
    "https://engine.example.com 같은 주소를 입력해 주세요.",
  "That pairing link isn’t complete. Copy all of it.":
    "연결 링크의 일부가 빠졌어요. 전체를 복사해 주세요.",
  "Use https://. Plain http:// needs localhost or a private IP.":
    "https://를 써 주세요. http://는 localhost나 사설 IP에만 쓸 수 있어요.",
  "No answer. Check your connection and paste the link again.":
    "응답이 없어요. 연결을 확인하고 링크를 다시 붙여넣어 주세요.",
  "No answer. For plain HTTP, start the address with http://.":
    "응답이 없어요. HTTP 서버라면 주소를 http://로 시작해 주세요.",
  "No answer. Check the address and your connection.":
    "응답이 없어요. 주소와 연결을 확인해 주세요.",
  "This isn’t a Croffle server. Check the address or ask your admin.":
    "Croffle 서버가 아니에요. 주소를 확인하거나 관리자에게 물어봐 주세요.",
  "This address answered, but not as a Croffle server.":
    "응답은 받았지만 Croffle 서버가 아니에요.",
  "The server page didn’t load. Check your connection and choose Connect.":
    "서버 페이지를 불러오지 못했어요. 연결을 확인하고 ‘연결’을 눌러 주세요.",
  "Croffle didn’t load. Check the connection and try again.":
    "Croffle을 불러오지 못했어요. 연결을 확인하고 다시 시도해 주세요.",
  "This device isn’t paired yet. Paste the full pairing link.":
    "아직 연결되지 않은 기기예요. 연결 링크 전체를 붙여넣어 주세요.",
  "This link may be used, expired or for a node. Get a new device link.":
    "이미 썼거나 만료됐거나 노드용 링크일 수 있어요. 새 기기 링크를 받아 주세요.",
  "Pairing didn’t finish. The link may be used or expired.":
    "기기 연결을 마치지 못했어요. 이미 썼거나 만료된 링크일 수 있어요.",
  "Couldn’t connect just now. Paste the link again.":
    "지금은 연결하지 못했어요. 링크를 다시 붙여넣어 주세요.",
  "Couldn’t connect just now. Try again.":
    "지금은 연결하지 못했어요. 다시 시도해 주세요.",

  // The review window.
  Close: "닫기",
  "Close this window and try again.": "이 창을 닫고 다시 시도해 주세요.",
  "Couldn’t send your answer": "답을 보내지 못했어요",
  "Couldn’t open this request": "이 요청을 열지 못했어요",
};

let korean = false;

/** Texts from now on are in `language`, a tag such as `ko-KR`. */
export function setLanguage(language) {
  korean = /^ko(?:-|$)/i.test(language);
  document.documentElement.lang = korean ? "ko" : "en";
}

/** The text that `english` names, with `values` for its `{name}`s. */
export function t(english, values = {}) {
  const text = (korean && KOREAN[english]) || english;
  return text.replace(/\{(\w+)\}/g, (_, name) => values[name]);
}

/** Puts the texts of the page itself, marked `data-t`, in the language. */
export function translatePage() {
  if (!korean) return;
  for (const element of document.querySelectorAll("[data-t]")) {
    const label = element.getAttribute("aria-label");
    if (label !== null) {
      element.setAttribute("aria-label", t(label));
      continue;
    }
    const english = element.textContent.trim().replace(/\s+/g, " ");
    const parts = t(english).split("*");
    element.replaceChildren(
      ...parts.map((part, index) => {
        if (index % 2 === 0) return part;
        const bold = document.createElement("strong");
        bold.textContent = part;
        return bold;
      }),
    );
  }
}

setLanguage(navigator.language);
