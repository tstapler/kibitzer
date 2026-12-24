package validate

import "strings"

// AllNonEmpty reports whether every field is non-blank and names the first blank.
func AllNonEmpty(fields map[string]string, order []string) (bool, string) {
	valid := true
	bad := ""
	for _, name := range order {
		if valid {
			if strings.TrimSpace(fields[name]) == "" {
				valid = false
				bad = name
			}
		}
	}
	return valid, bad
}
