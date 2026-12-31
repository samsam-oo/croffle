# syntax=docker/dockerfile:1

# Embedding sidecar for semantic document search: Hugging Face Text
# Embeddings Inference (Apache-2.0), CPU build, serving
# intfloat/multilingual-e5-small (MIT; 384 dimensions, about 100 languages
# including Korean and English). Built by deploy/compose.semantic.yaml:
#   docker compose --env-file .env -f deploy/compose.yaml \
#     -f deploy/compose.semantic.yaml build embeddings
#
# The build downloads the model files of the pinned revision from Hugging
# Face once, on this machine, and checks each against the SHA-256 pinned
# here (the Git LFS object IDs of the large files). The image then holds
# everything it needs: it never downloads at start (HF_HUB_OFFLINE=1), runs
# without any network route out, and receives only the passages and queries
# the engine sends it. Changing the revision needs the matching digests, and
# the engine's MODEL constant (engine/crates/records/src/documents/embeddings.rs) must name
# it so that stored embeddings are recomputed.
#
# The upstream CPU image exists for linux/amd64 only.

FROM ghcr.io/huggingface/text-embeddings-inference:cpu-1.9.4@sha256:2538ea1c9640d3763b15af668039d24172d063b42337b0c27796fc2be180c78d

ADD --checksum=sha256:69137736cab8b8903a07fe8afaafdda25aac55415a12a55d1bffa9f581abf959 --chmod=0444 \
    https://huggingface.co/intfloat/multilingual-e5-small/resolve/614241f622f53c4eeff9890bdc4f31cfecc418b3/config.json \
    /opt/croffle/multilingual-e5-small/config.json
ADD --checksum=sha256:0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39 --chmod=0444 \
    https://huggingface.co/intfloat/multilingual-e5-small/resolve/614241f622f53c4eeff9890bdc4f31cfecc418b3/tokenizer.json \
    /opt/croffle/multilingual-e5-small/tokenizer.json
ADD --checksum=sha256:1a55775f53449dac10a2bcbc312469fac40b96d53198c407081a831f81c98477 --chmod=0444 \
    https://huggingface.co/intfloat/multilingual-e5-small/resolve/614241f622f53c4eeff9890bdc4f31cfecc418b3/model.safetensors \
    /opt/croffle/multilingual-e5-small/model.safetensors
# ADD --chmod applies to the directories it creates as well; make them
# traversable for the runtime user.
RUN chmod 0755 /opt/croffle /opt/croffle/multilingual-e5-small

ENV HF_HUB_OFFLINE=1
# An unprivileged user; the model files are world-readable and nothing is
# written outside /tmp.
USER 65532:65532
EXPOSE 8080
# Mean pooling, as the model card specifies. The engine adds the "query: "
# and "passage: " prefixes the model was trained with, asks for normalized
# vectors, and lets the server truncate inputs beyond 512 tokens.
CMD ["--model-id", "/opt/croffle/multilingual-e5-small", "--pooling", "mean", "--hostname", "0.0.0.0", "--port", "8080", "--json-output"]
