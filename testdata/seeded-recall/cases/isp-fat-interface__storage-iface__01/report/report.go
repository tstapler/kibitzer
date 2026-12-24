package report

import "m/storage"

func Size(s storage.Storage, k string) int { return s.Stat(k) }
