package main
func f(x any) int {
	switch x.(type) {
	case int:
		return 1
	case string:
		return 2
	case bool:
		return 3
	case float64:
		return 4
	}
	return 0
}
func main() {}
