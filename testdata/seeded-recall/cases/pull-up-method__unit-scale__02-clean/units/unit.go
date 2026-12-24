package units

import "math"

type Unit struct{ Factor float64 }

func (u *Unit) Convert(v float64) float64 { return v * u.Factor }
func (u *Unit) Round(v float64) float64   { return math.Round(v*100) / 100 }
