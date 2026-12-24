package scanner

import "strings"

type File struct {
	Path string
	Size int64
	Link bool
}

// Collect lists files worth indexing.
func Collect(files []File) []string {
	var out []string
	for _, f := range files {
		if strings.HasSuffix(f.Path, ".tmp") {
			continue
		}
		if strings.HasSuffix(f.Path, ".swp") {
			continue
		}
		if strings.HasPrefix(f.Path, ".git/") {
			continue
		}
		if f.Size == 0 {
			continue
		}
		if f.Link {
			continue
		}
		out = append(out, f.Path)
	}
	return out
}
