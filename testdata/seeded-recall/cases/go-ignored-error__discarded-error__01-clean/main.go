package demo

import (
	"encoding/json"
	"fmt"
	"os"
	"strconv"
)

type Settings struct {
	Name    string `json:"name"`
	Workers int    `json:"workers"`
}

func LoadSettings(path string) (Settings, error) {
	raw, err := os.ReadFile(path)
	if err != nil {
		return Settings{}, fmt.Errorf("read settings: %w", err)
	}
	var s Settings
	if err := json.Unmarshal(raw, &s); err != nil {
		return Settings{}, fmt.Errorf("parse settings: %w", err)
	}
	if s.Workers == 0 {
		s.Workers, err = strconv.Atoi(os.Getenv("WORKERS"))
		if err != nil {
			return Settings{}, fmt.Errorf("WORKERS: %w", err)
		}
	}
	return s, nil
}
