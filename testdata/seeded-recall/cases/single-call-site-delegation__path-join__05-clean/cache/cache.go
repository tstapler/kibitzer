package cache

import "path/filepath"

func Open(key string) string { return filepath.Join("/var/cache/app", key) }
