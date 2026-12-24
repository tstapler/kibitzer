package api

import "net/http"

func CancelOrder(w http.ResponseWriter, r *http.Request) {
	if _, ok := decodeOrder(w, r); !ok {
		return
	}
	w.WriteHeader(http.StatusNoContent)
}
