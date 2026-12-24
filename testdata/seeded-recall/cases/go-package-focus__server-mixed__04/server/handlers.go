package server

import "net/http"

func Health(w http.ResponseWriter, r *http.Request)  { w.Write([]byte("ok")) }
func Version(w http.ResponseWriter, r *http.Request) { w.Write([]byte("v1")) }
