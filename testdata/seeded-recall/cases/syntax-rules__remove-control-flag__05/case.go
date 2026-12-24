package lexer

import "unicode"

// FirstWord returns the first run of letters in s.
func FirstWord(s string) string {
	start, end := -1, -1
	finished := false
	for i, r := range s {
		if finished {
			continue
		}
		if unicode.IsLetter(r) {
			if start < 0 {
				start = i
			}
			end = i + len(string(r))
		} else if start >= 0 {
			finished = true
		}
	}
	if start < 0 {
		return ""
	}
	return s[start:end]
}
