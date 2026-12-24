package api

import (
	"encoding/json"
	"net/http"
)

type OrderReq struct {
	ID  string
	Qty int
}

func CreateOrder(w http.ResponseWriter, r *http.Request) {
	var req OrderReq
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		http.Error(w, "bad request", http.StatusBadRequest)
		return
	}
	if req.ID == "" {
		http.Error(w, "missing id", http.StatusBadRequest)
		return
	}
	w.WriteHeader(http.StatusCreated)
}
