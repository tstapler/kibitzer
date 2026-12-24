package filelock

import "os"

func Lock(path string) (*os.File, error) { return os.OpenFile(path, os.O_CREATE|os.O_EXCL, 0o600) }
