package users

type Getter interface {
	ByID(id int) string
	ByEmail(e string) string
}

type Mutator interface {
	Create(name string) int
	Rename(id int, name string)
	Delete(id int)
}

type Counter interface{ Count() int }

type Searcher interface{ Search(q string) []string }

type Archiver interface {
	Export() []byte
	Import([]byte)
}
