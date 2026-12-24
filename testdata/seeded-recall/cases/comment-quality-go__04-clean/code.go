package text

// Truncate cuts s to at most n bytes; it can split a multi-byte rune.
func Truncate(s string, n int) string {
	if len(s) <= n {
		return s
	}
	return s[:n]
}
