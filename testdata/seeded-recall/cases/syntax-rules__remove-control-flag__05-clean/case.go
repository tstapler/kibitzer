package lexer

import "unicode"

// FirstWord returns the first run of letters in s.
func FirstWord(s string) string {
	start, end := -1, -1
	for i, r := range s {
		if unicode.IsLetter(r) {
			if start < 0 {
				start = i
			}
			end = i + len(string(r))
		} else if start >= 0 {
			break
		}
	}
	if start < 0 {
		return ""
	}
	return s[start:end]
}
