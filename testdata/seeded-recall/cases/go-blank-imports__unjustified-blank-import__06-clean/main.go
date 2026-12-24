package assets

import (
	"io/fs"
	"strings"

	_ "embed" // required for the //go:embed directive below
)

// Version is injected at build time.
var Version = "dev"

//go:embed banner.txt
var banner string

func Banner() string { return strings.TrimSpace(banner) + " " + Version }

func Names(fsys fs.FS) ([]string, error) {
	entries, err := fs.ReadDir(fsys, ".")
	if err != nil {
		return nil, err
	}
	var out []string
	for _, e := range entries {
		out = append(out, e.Name())
	}
	return out, nil
}
