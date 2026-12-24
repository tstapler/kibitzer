package metrics

import "fmt"

func Emit(name string, v float64) string { return fmt.Sprintf("%s=%g", name, v) }
