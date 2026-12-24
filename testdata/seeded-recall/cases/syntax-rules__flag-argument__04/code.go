package render

import (
	"encoding/json"
	"strings"
)

func Dump(v any, compact bool) (string, error) {
	if compact {
		b, err := json.Marshal(v)
		return string(b), err
	}
	b, err := json.MarshalIndent(v, "", "  ")
	if err != nil {
		return "", err
	}
	return strings.TrimSpace(string(b)) + "\n", nil
}
