package main

import (
	"log"
	"net"

	"github.com/zexianchoo/openplayer/internal/rtsp"
)

func main() {
	listener, err := net.Listen("tcp", "127.0.0.1:7000")
	if err != nil {
		log.Fatal(err)
	}
	defer listener.Close()
	log.Printf("OpenPlayer RTSP prototype on %s", listener.Addr())
	for {
		conn, err := listener.Accept()
		if err != nil {
			log.Fatal(err)
		}
		go rtsp.ServeConn(conn)
	}
}
