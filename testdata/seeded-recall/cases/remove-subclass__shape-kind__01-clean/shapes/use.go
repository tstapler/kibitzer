package shapes

func Describe(k interface {
	Kind() string
	Sides() int
}) string {
	return k.Kind()
}
