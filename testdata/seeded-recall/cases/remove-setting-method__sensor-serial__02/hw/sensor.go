package hw

type Sensor struct {
	serial string
	unit   string
}

func (s *Sensor) SetSerial(v string) { s.serial = v }
func (s *Sensor) Serial() string     { return s.serial }
func (s *Sensor) Unit() string       { return s.unit }
