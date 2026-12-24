package api

import (
	"encoding/json"
	"io"
	"net/http"
	"strings"
	"sync"
)

type OrderReq struct {
	ID     string
	Qty    int
	Reason string
}

var orders sync.Map

func CreateOrder(w http.ResponseWriter, r *http.Request) {
	var req OrderReq
	dec := json.NewDecoder(io.LimitReader(r.Body, 1<<20))
	dec.DisallowUnknownFields()
	if err := dec.Decode(&req); err != nil {
		http.Error(w, "bad request: "+err.Error(), http.StatusBadRequest)
		return
	}
	if strings.TrimSpace(req.ID) == "" {
		http.Error(w, "missing id", http.StatusBadRequest)
		return
	}
	if req.Qty <= 0 {
		http.Error(w, "qty must be positive", http.StatusUnprocessableEntity)
		return
	}
	orders.Store(req.ID, req.Qty)
	w.WriteHeader(http.StatusCreated)
}

func CancelOrder(w http.ResponseWriter, r *http.Request) {
	var req OrderReq
	dec := json.NewDecoder(io.LimitReader(r.Body, 1<<20))
	dec.DisallowUnknownFields()
	if err := dec.Decode(&req); err != nil {
		http.Error(w, "bad request: "+err.Error(), http.StatusBadRequest)
		return
	}
	if strings.TrimSpace(req.ID) == "" {
		http.Error(w, "missing id", http.StatusBadRequest)
		return
	}
	if _, ok := orders.Load(req.ID); !ok {
		http.Error(w, "no such order", http.StatusNotFound)
		return
	}
	orders.Delete(req.ID)
	w.WriteHeader(http.StatusNoContent)
}
