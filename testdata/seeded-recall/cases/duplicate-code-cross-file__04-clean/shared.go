package api

import (
	"encoding/json"
	"net/http"
)

func decodeOrder(w http.ResponseWriter, r *http.Request) (OrderReq, bool) {
	var req OrderReq
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		http.Error(w, "bad request", http.StatusBadRequest)
		return req, false
	}
	if req.ID == "" {
		http.Error(w, "missing id", http.StatusBadRequest)
		return req, false
	}
	return req, true
}
