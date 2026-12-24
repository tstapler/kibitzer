package api

import "net/http"

type OrderReq struct {
	ID  string
	Qty int
}

func CreateOrder(w http.ResponseWriter, r *http.Request) {
	if _, ok := decodeOrder(w, r); !ok {
		return
	}
	w.WriteHeader(http.StatusCreated)
}
