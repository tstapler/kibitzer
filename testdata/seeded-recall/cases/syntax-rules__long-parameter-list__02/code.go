package httpd

import (
	"crypto/tls"
	"net/http"
	"time"
)

func StartServer(addr string, readTimeout, writeTimeout, idleTimeout time.Duration, maxHeaderBytes int, certFile, keyFile string, handler http.Handler, enableHTTP2 bool) error {
	srv := &http.Server{
		Addr:           addr,
		Handler:        handler,
		ReadTimeout:    readTimeout,
		WriteTimeout:   writeTimeout,
		IdleTimeout:    idleTimeout,
		MaxHeaderBytes: maxHeaderBytes,
	}
	if !enableHTTP2 {
		srv.TLSNextProto = map[string]func(*http.Server, *tls.Conn, http.Handler){}
	}
	if certFile != "" && keyFile != "" {
		return srv.ListenAndServeTLS(certFile, keyFile)
	}
	return srv.ListenAndServe()
}
