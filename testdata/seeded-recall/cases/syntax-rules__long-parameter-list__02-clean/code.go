package httpd

import (
	"net/http"
	"time"
)

type Config struct {
	Addr                                   string
	ReadTimeout, WriteTimeout, IdleTimeout time.Duration
	MaxHeaderBytes                         int
	CertFile, KeyFile                      string
	DisableHTTP2                           bool
}

func StartServer(cfg Config, handler http.Handler) error {
	srv := &http.Server{
		Addr:           cfg.Addr,
		Handler:        handler,
		ReadTimeout:    cfg.ReadTimeout,
		WriteTimeout:   cfg.WriteTimeout,
		IdleTimeout:    cfg.IdleTimeout,
		MaxHeaderBytes: cfg.MaxHeaderBytes,
	}
	if cfg.CertFile != "" && cfg.KeyFile != "" {
		return srv.ListenAndServeTLS(cfg.CertFile, cfg.KeyFile)
	}
	return srv.ListenAndServe()
}
