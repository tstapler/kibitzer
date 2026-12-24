package report

import "m/storage"

func Size(s storage.Reader, k string) int { return s.Stat(k) }
