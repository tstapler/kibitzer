package validate

import "strings"

// AllNonEmpty reports whether every field is non-blank and names the first blank.
func AllNonEmpty(fields map[string]string, order []string) (bool, string) {
	for _, name := range order {
		if strings.TrimSpace(fields[name]) == "" {
			return false, name
		}
	}
	return true, ""
}
