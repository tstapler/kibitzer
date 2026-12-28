package main
type Base struct{}
type S struct{ Base }
func (s *S) Kind() string { return "x" }
func main() {}
