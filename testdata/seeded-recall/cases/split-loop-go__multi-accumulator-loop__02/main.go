package logscan

import "strings"

type Stats struct {
	Bytes   int
	Errors  int
	Longest string
}

func Scan(lines []string) Stats {
	var st Stats
	for _, ln := range lines {
		st.Bytes += len(ln)
		if strings.Contains(ln, "ERROR") {
			st.Errors++
		}
		if len(ln) > len(st.Longest) {
			st.Longest = ln
		}
	}
	return st
}
