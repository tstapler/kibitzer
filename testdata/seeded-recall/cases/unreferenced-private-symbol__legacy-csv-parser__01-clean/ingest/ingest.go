package ingest

import "strings"

func Load(line string) []string { return strings.Split(line, ",") }
