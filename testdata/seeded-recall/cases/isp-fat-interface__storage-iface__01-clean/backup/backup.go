package backup

import "m/storage"

func Save(s storage.Snapshotter) string { return s.Snapshot() }
