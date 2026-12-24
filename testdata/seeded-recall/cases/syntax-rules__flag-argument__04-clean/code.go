package render

import (
	"encoding/json"
	"strings"
)

func DumpCompact(v any) (string, error) {
	b, err := json.Marshal(v)
	return string(b), err
}

func DumpPretty(v any) (string, error) {
	b, err := json.MarshalIndent(v, "", "  ")
	if err != nil {
		return "", err
	}
	return strings.TrimSpace(string(b)) + "\n", nil
}
