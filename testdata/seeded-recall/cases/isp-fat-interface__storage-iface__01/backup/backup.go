package backup

import "m/storage"

func Save(s storage.Storage) string { return s.Snapshot() }
