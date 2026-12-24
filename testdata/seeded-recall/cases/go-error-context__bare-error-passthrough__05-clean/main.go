package manifest

import (
	"encoding/json"
	"fmt"
	"os"
)

type Manifest struct {
	Name  string   `json:"name"`
	Files []string `json:"files"`
}

func (m *Manifest) validate() error {
	if m.Name == "" {
		return fmt.Errorf("manifest has no name")
	}
	return nil
}

func Load(path string) (*Manifest, error) {
	raw, err := os.ReadFile(path)
	if err != nil {
		return nil, fmt.Errorf("read manifest %s: %w", path, err)
	}
	var m Manifest
	if err := json.Unmarshal(raw, &m); err != nil {
		return nil, fmt.Errorf("parse manifest %s: %w", path, err)
	}
	for _, f := range m.Files {
		if _, err := os.Stat(f); err != nil {
			return nil, fmt.Errorf("manifest %s lists missing file: %w", path, err)
		}
	}
	if err := m.validate(); err != nil {
		return nil, fmt.Errorf("validate manifest %s: %w", path, err)
	}
	return &m, nil
}
