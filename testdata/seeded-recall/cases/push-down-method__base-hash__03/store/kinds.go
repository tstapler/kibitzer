package store

type Blob struct{ Entity }
type User struct{ Entity }
type Session struct{ Entity }

func Verify(b *Blob, want byte) bool  { return b.Checksum() == want }
func Keys(u *User, s *Session) string { return u.Key() + s.Key() }
