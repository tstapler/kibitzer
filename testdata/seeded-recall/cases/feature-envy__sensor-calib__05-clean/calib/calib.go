package calib

import "m/sensor"

type Calibrator struct{ offset float64 }

func (c *Calibrator) Apply(s *sensor.Sensor) float64 { return s.Reading() + c.offset }
