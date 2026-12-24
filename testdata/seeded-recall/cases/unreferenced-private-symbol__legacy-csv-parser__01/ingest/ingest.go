package ingest

import "strings"

func Load(line string) []string { return strings.Split(line, ",") }

func parseLegacyCSV(raw string) [][]string {
	var rows [][]string
	for _, ln := range strings.Split(raw, "\n") {
		ln = strings.TrimSpace(ln)
		if ln == "" || strings.HasPrefix(ln, "#") {
			continue
		}
		cells := strings.Split(ln, ";")
		for i := range cells {
			cells[i] = strings.Trim(cells[i], "\"")
		}
		rows = append(rows, cells)
	}
	return rows
}
