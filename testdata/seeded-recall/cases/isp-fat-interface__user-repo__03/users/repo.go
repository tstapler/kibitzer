package users

type Repo interface {
	ByID(id int) string
	ByEmail(e string) string
	Create(name string) int
	Rename(id int, name string)
	Delete(id int)
	Count() int
	Search(q string) []string
	Export() []byte
	Import([]byte)
}
