package calib

import "m/sensor"

type Calibrator struct{ offset float64 }

func (c *Calibrator) Apply(s *sensor.Sensor) float64 {
	v := s.Raw*s.Gain + s.Bias
	if v < 0 {
		v = 0
	}
	return v + c.offset
}
