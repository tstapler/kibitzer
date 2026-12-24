package geom

import "math"

func Dist(x1, y1, x2, y2 float64) float64 { return math.Hypot(x2-x1, y2-y1) }
