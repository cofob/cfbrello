# The build context has the static binaries: amd64/cfbrello and arm64/cfbrello.
FROM --platform=$BUILDPLATFORM busybox:stable AS data
RUN mkdir /data

FROM scratch
ARG TARGETARCH
COPY --chmod=755 ${TARGETARCH}/cfbrello /cfbrello
COPY --from=data --chown=10001:10001 /data /data
ENV CFBRELLO_LISTEN=0.0.0.0:8080 CFBRELLO_DATA_DIR=/data
USER 10001:10001
VOLUME /data
EXPOSE 8080
ENTRYPOINT ["/cfbrello"]
