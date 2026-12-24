package fetch

import (
	"io"
	"net/http"
	"strings"
)

func PageTitle(url string) string {
	resp, err := http.Get(url)
	if err != nil {
		return ""
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(resp.Body)
	text := string(body)
	start := strings.Index(text, "<title>")
	end := strings.Index(text, "</title>")
	if start < 0 || end < start {
		return ""
	}
	return strings.TrimSpace(text[start+len("<title>") : end])
}
