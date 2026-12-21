// Package rtsp implements the receiver's control channel.
package rtsp

import (
	"bufio"
	"fmt"
	"io"
	"net"
	"net/textproto"
	"strconv"
	"strings"
	"time"
)

// ServeConn accepts sequential, bodyless requests. Close on unknown framing
// rather than interpreting unread payload bytes as the next request.
func ServeConn(c net.Conn) {
	defer c.Close()
	limit := &io.LimitedReader{R: c}
	buf := bufio.NewReader(limit)
	reader := textproto.NewReader(buf)
	for {
		if c.SetDeadline(time.Now().Add(15*time.Second)) != nil {
			return
		}
		limit.N = 16384 - int64(buf.Buffered())
		line, err := reader.ReadLine()
		if err != nil {
			return
		}
		parts := strings.Fields(line)
		if len(parts) != 3 || parts[2] != "RTSP/1.0" {
			return
		}
		headers, err := reader.ReadMIMEHeader()
		if err != nil {
			return
		}
		seq := headers.Get("CSeq")
		_, err = strconv.ParseUint(seq, 10, 32)
		lengths := headers.Values("Content-Length")
		if err != nil || len(headers.Values("CSeq")) != 1 || len(headers.Values("Transfer-Encoding")) != 0 || len(lengths) > 1 || (len(lengths) == 1 && lengths[0] != "0") {
			io.WriteString(c, "RTSP/1.0 400 Bad Request\r\nContent-Length: 0\r\n\r\n")
			return
		}
		status := "200 OK"
		if parts[0] != "OPTIONS" {
			status = "501 Not Implemented"
		}
		if _, err := fmt.Fprintf(c, "RTSP/1.0 %s\r\nCSeq: %s\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n", status, seq); err != nil {
			return
		}
	}
}
