package export

type Exporter interface {
	Emit(rec string) error
	Flush() error
	Close() error
	Name() string
	Batch() int
	Retries() int
}
