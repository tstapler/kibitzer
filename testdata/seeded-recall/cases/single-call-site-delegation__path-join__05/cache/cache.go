package cache

import "path/filepath"

func Open(key string) string { return cachePath(key) }

func cachePath(key string) string { return filepath.Join("/var/cache/app", key) }
