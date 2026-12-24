package scanner

import "strings"

type File struct {
	Path string
	Size int64
	Link bool
}

func shouldSkip(f File) bool {
	return strings.HasSuffix(f.Path, ".tmp") ||
		strings.HasSuffix(f.Path, ".swp") ||
		strings.HasPrefix(f.Path, ".git/") ||
		f.Size == 0 ||
		f.Link
}

// Collect lists files worth indexing.
func Collect(files []File) []string {
	var out []string
	for _, f := range files {
		if shouldSkip(f) {
			continue
		}
		out = append(out, f.Path)
	}
	return out
}
