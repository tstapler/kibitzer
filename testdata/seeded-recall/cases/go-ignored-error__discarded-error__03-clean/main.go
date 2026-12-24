package fetch

import (
	"fmt"
	"io"
	"net/http"
	"strings"
)

func PageTitle(url string) (string, error) {
	resp, err := http.Get(url)
	if err != nil {
		return "", err
	}
	defer resp.Body.Close()
	body, err := io.ReadAll(resp.Body)
	if err != nil {
		return "", fmt.Errorf("read %s: %w", url, err)
	}
	text := string(body)
	start := strings.Index(text, "<title>")
	end := strings.Index(text, "</title>")
	if start < 0 || end < start {
		return "", nil
	}
	return strings.TrimSpace(text[start+len("<title>") : end]), nil
}
