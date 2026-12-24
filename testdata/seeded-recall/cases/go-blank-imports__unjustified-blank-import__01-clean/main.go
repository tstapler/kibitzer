package main

import (
	"log"
	"net/http"
	// Registers /debug/pprof handlers on http.DefaultServeMux.
	_ "net/http/pprof"
)

func main() {
	log.Fatal(http.ListenAndServe("localhost:6060", nil))
}
