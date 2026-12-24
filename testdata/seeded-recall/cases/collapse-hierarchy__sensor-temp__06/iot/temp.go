package iot

type TempSensor struct {
	Sensor
}

func (t *TempSensor) Celsius() float64 { return t.Read() }
