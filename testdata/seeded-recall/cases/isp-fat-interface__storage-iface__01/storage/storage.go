package storage

type Storage interface {
	Read(k string) []byte
	Write(k string, v []byte)
	Delete(k string)
	List(prefix string) []string
	Stat(k string) int
	Copy(a, b string)
	Move(a, b string)
	Lock(k string)
	Unlock(k string)
	Snapshot() string
	Restore(s string)
	Close() error
}
