package blob

type S3Store struct {
	Store
	Prefix string
	Region string
	Bucket string
}

func (s *S3Store) Key(k string) string { return s.Prefix + k }
