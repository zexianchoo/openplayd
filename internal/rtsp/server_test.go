package rtsp

import (
	"bufio"
	"io"
	"net"
	"net/textproto"
	"testing"
	"time"
)

func TestControlSequence(t *testing.T) {
	client, server := net.Pipe()
	defer client.Close()
	client.SetDeadline(time.Now().Add(2 * time.Second))
	go ServeConn(server)
	reader := textproto.NewReader(bufio.NewReader(client))
	for _, tc := range []struct{ request, status, seq string }{
		{"OPTIONS * RTSP/1.0\r\ncseq: 01", "200 OK", "01"},
		{"PLAY * RTSP/1.0\r\nCSeq: 2", "501 Not Implemented", "2"},
		{"OPTIONS * RTSP/1.0\r\nCSeq: 3\r\nContent-Length: 1", "400 Bad Request", ""},
	} {
		if _, err := io.WriteString(client, tc.request+"\r\n\r\n"); err != nil {
			t.Fatal(err)
		}
		line, err := reader.ReadLine()
		if err != nil || line != "RTSP/1.0 "+tc.status {
			t.Fatalf("status %q: %v", line, err)
		}
		h, err := reader.ReadMIMEHeader()
		if err != nil || h.Get("CSeq") != tc.seq || h.Get("Content-Length") != "0" {
			t.Fatalf("headers %v: %v", h, err)
		}
		if tc.seq != "" && h.Get("Public") != "OPTIONS" {
			t.Fatal("unexpected capabilities")
		}
	}
	if _, err := reader.ReadLine(); err != io.EOF {
		t.Fatalf("expected EOF, got %v", err)
	}
}
