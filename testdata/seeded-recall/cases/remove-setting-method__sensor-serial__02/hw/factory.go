package hw

func Make(serial string) *Sensor {
	s := &Sensor{unit: "C"}
	s.SetSerial(serial)
	return s
}
