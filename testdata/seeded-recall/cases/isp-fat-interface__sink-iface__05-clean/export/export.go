package export

type Emitter interface{ Emit(rec string) error }

type Exporter interface {
	Emitter
	Flush() error
	Close() error
}

type Config interface {
	Name() string
	Batch() int
	Retries() int
}
