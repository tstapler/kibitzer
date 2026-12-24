package demo

import (
	"encoding/json"
	"os"
	"strconv"
)

type Settings struct {
	Name    string `json:"name"`
	Workers int    `json:"workers"`
}

func LoadSettings(path string) Settings {
	raw, _ := os.ReadFile(path)
	var s Settings
	_ = json.Unmarshal(raw, &s)
	if s.Workers == 0 {
		s.Workers, _ = strconv.Atoi(os.Getenv("WORKERS"))
	}
	return s
}
