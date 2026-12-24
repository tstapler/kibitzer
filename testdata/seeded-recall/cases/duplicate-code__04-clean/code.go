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

func decodeOrder(w http.ResponseWriter, r *http.Request) (OrderReq, bool) {
	var req OrderReq
	dec := json.NewDecoder(io.LimitReader(r.Body, 1<<20))
	dec.DisallowUnknownFields()
	if err := dec.Decode(&req); err != nil {
		http.Error(w, "bad request: "+err.Error(), http.StatusBadRequest)
		return OrderReq{}, false
	}
	if strings.TrimSpace(req.ID) == "" {
		http.Error(w, "missing id", http.StatusBadRequest)
		return OrderReq{}, false
	}
	return req, true
}

func CreateOrder(w http.ResponseWriter, r *http.Request) {
	req, ok := decodeOrder(w, r)
	if !ok {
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
	req, ok := decodeOrder(w, r)
	if !ok {
		return
	}
	if _, found := orders.Load(req.ID); !found {
		http.Error(w, "no such order", http.StatusNotFound)
		return
	}
	orders.Delete(req.ID)
	w.WriteHeader(http.StatusNoContent)
}
