# [wip] openplayer

An independent, cross-platform AirPlay receiver project written in Go. The goal is to receive screen mirroring and audio on macOS, Linux, and Windows.

**Early prototype:** Only RTSP `OPTIONS` is implemented. The server listens on `127.0.0.1:7000` and does not advertise itself on the network. Discovery, pairing, streaming, and media playback are not implemented yet.

## Run locally

With Go 1.22 or newer:

```sh
go test ./...
go run ./cmd/openplayer
```

In a second terminal, send a capability request with a version of curl that supports RTSP:

```sh
curl -i -X OPTIONS rtsp://127.0.0.1:7000/
```

The server responds with `200 OK`, echoes the request sequence number, and advertises `Public: OPTIONS`.
