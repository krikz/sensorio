//
// Датчик LSM6DS3 для эмулятора Renode: ровно те регистры, которыми пользуется прошивка sensorio.
// Движение берёт из файла (208 строк в секунду: gx,gy,gz рад/с, ax,ay,az м/с²); кончился файл - стоит, как стоял.
// Питание - вход 0: пока на нём ноль, датчик молчит, как настоящий без питания.
//
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;

using Antmicro.Renode.Core;
using Antmicro.Renode.Logging;
using Antmicro.Renode.Peripherals.I2C;
using Antmicro.Renode.Peripherals.Timers;

namespace Antmicro.Renode.Peripherals.Sensors
{
    public class LSM6DS3 : II2CPeripheral, IGPIOReceiver
    {
        public LSM6DS3(IMachine machine)
        {
            INT1 = new GPIO();
            sampler = new LimitTimer(machine.ClockSource, TimerFrequency, this, "sampler", TimerFrequency / 208, eventEnabled: true);
            sampler.LimitReached += TakeSample;
            Reset();
        }

        public void Reset()
        {
            Array.Clear(registers, 0, registers.Length);
            registers[Ctrl3] = 0x04;
            fifo.Clear();
            wordsRead = 0;
            overrun = false;
            woken = false;
            previous = null;
            sampler.Enabled = true;
            Update();
        }

        public void OnGPIO(int number, bool value)
        {
            if(number != 0 || value == powered)
            {
                return;
            }
            powered = value;
            frozen = false;
            this.Log(LogLevel.Info, powered ? "питание подано" : "питание снято");
            Reset();
        }

        public void Write(byte[] data)
        {
            if(!powered || frozen || data.Length == 0)
            {
                return;
            }
            address = data[0];
            for(var index = 1; index < data.Length; index++)
            {
                WriteRegister(address, data[index]);
                address++;
            }
        }

        public byte[] Read(int count = 1)
        {
            var result = new byte[count];
            for(var index = 0; index < count; index++)
            {
                result[index] = powered && !frozen ? ReadRegister(address) : (byte)0xFF;
                address = address == FifoData + 1 ? (byte)FifoData : (byte)(address + 1);
            }
            return result;
        }

        public void FinishTransmission()
        {
        }

        // Толкнуть датчик: то же, что резкое движение, пока он дремлет.
        public void Knock()
        {
            knocked = true;
        }

        // Дошёл ли провод INT1 до чипа.
        public bool Wired { get; set; } = true;

        // Зависнуть: молчать, пока не снимут питание.
        public void Freeze()
        {
            frozen = true;
            this.Log(LogLevel.Info, "завис");
            Update();
        }

        // Настоящий датчик меряет не ровно 208 раз в секунду. 1.02 - на два процента чаще.
        public decimal Haste
        {
            get => haste;
            set
            {
                haste = value;
                sampler.Limit = (ulong)(TimerFrequency / (208 * value));
                this.Log(LogLevel.Info, "спешка {0}", value);
            }
        }

        public string Motion
        {
            get => motionPath;
            set
            {
                motionPath = value;
                motion.Clear();
                foreach(var line in File.ReadLines(value))
                {
                    if(line.Length == 0 || line[0] == '#')
                    {
                        continue;
                    }
                    var cells = line.Split(',');
                    var sample = new short[6];
                    for(var word = 0; word < 6; word++)
                    {
                        var unit = word < 3 ? GyroUnit : AccelUnit;
                        var raw = Math.Round(double.Parse(cells[word], CultureInfo.InvariantCulture) / unit);
                        sample[word] = (short)Math.Max(short.MinValue, Math.Min(short.MaxValue, raw));
                    }
                    motion.Add(sample);
                }
                this.Log(LogLevel.Info, "движение: {0} отсчётов", motion.Count);
            }
        }

        // Сколько отсчётов легло в очередь с начала записи: строка файла, с которой началась запись, - StreamStart.
        public int StreamStart { get; private set; }

        public GPIO INT1 { get; }

        public byte Identity { get; set; } = 0x69;

        private void WriteRegister(byte register, byte value)
        {
            if(register == Ctrl3 && (value & 0x01) != 0)
            {
                Reset();
                return;
            }
            if(register < registers.Length)
            {
                registers[register] = value;
            }
            if(register == FifoCtrl5 && (value & 0x07) == 0)
            {
                fifo.Clear();
                wordsRead = 0;
                overrun = false;
            }
            Update();
        }

        private byte ReadRegister(byte register)
        {
            switch(register)
            {
            case WhoAmI:
                return Identity;
            case FifoStatus1:
                return (byte)fifo.Count;
            case FifoStatus1 + 1:
                return (byte)(((fifo.Count >> 8) & 0x07) | (fifo.Count == 0 ? 0x10 : 0) | (overrun ? 0x40 : 0)
                              | (fifo.Count >= Threshold ? 0x80 : 0));
            case FifoStatus1 + 2:
                return (byte)(wordsRead % 6);
            case FifoStatus1 + 3:
                return 0;
            case FifoData:
                current = fifo.Count > 0 ? fifo.Dequeue() : (short)0;
                wordsRead++;
                Update();
                return (byte)current;
            case FifoData + 1:
                return (byte)(current >> 8);
            case WakeUpSource:
                var source = (byte)(woken ? 0x08 : 0x00);
                woken = false;
                Update();
                return source;
            default:
                return register < registers.Length ? registers[register] : (byte)0;
            }
        }

        private void TakeSample()
        {
            if(!powered || (registers[Ctrl1Accel] & 0xF0) == 0)
            {
                return;
            }
            taken++;
            var sample = motion.Count == 0 ? AtRest : motion[Math.Min(taken, motion.Count) - 1];
            var recording = (registers[FifoCtrl5] & 0x07) == 6 && (registers[Ctrl2Gyro] & 0xF0) != 0;
            if(recording)
            {
                if(wordsRead == 0 && fifo.Count == 0)
                {
                    StreamStart = taken - 1;
                    this.Log(LogLevel.Info, "запись с отсчёта {0}", StreamStart);
                }
                if(fifo.Count + 6 > FifoWords)
                {
                    overrun = true;
                    fifo.Clear();
                }
                foreach(var word in sample)
                {
                    fifo.Enqueue(word);
                }
            }
            else if((registers[Md1] & 0x20) != 0 && taken % 8 == 0)
            {
                // Экономный режим, 26 раз в секунду, предел ±2 g: порог - в 1/64 предела.
                var threshold = (registers[WakeUpThreshold] & 0x3F) * 2 * 9.80665 / 64;
                for(var axis = 0; previous != null && axis < 3; axis++)
                {
                    woken |= Math.Abs(sample[3 + axis] - previous[3 + axis]) * AccelUnit > threshold;
                }
                woken |= knocked;
                knocked = false;
                previous = sample;
            }
            Update();
        }

        private void Update()
        {
            var full = (registers[Int1Ctrl] & 0x08) != 0 && Threshold > 0 && fifo.Count >= Threshold;
            var motionSeen = (registers[Md1] & 0x20) != 0 && woken;
            var idlesHigh = (registers[Ctrl3] & 0x20) != 0;
            INT1.Set(Wired && powered && !frozen && (full || motionSeen) != idlesHigh);
        }

        private int Threshold => registers[FifoCtrl1] | (registers[FifoCtrl2] & 0x0F) << 8;

        private const int TimerFrequency = 1000000;
        private const int FifoWords = 2048;
        private const double GyroUnit = 0.07 * Math.PI / 180;
        private const double AccelUnit = 0.000488 * 9.80665;

        private const byte FifoCtrl1 = 0x06;
        private const byte FifoCtrl2 = 0x07;
        private const byte FifoCtrl5 = 0x0A;
        private const byte Int1Ctrl = 0x0D;
        private const byte WhoAmI = 0x0F;
        private const byte Ctrl1Accel = 0x10;
        private const byte Ctrl2Gyro = 0x11;
        private const byte Ctrl3 = 0x12;
        private const byte WakeUpSource = 0x1B;
        private const byte FifoStatus1 = 0x3A;
        private const byte FifoData = 0x3E;
        private const byte WakeUpThreshold = 0x5B;
        private const byte Md1 = 0x5E;

        private static readonly short[] AtRest = { 0, 0, 0, 0, 0, 2049 };

        private readonly LimitTimer sampler;
        private readonly byte[] registers = new byte[0x80];
        private readonly Queue<short> fifo = new Queue<short>();
        private readonly List<short[]> motion = new List<short[]>();
        private string motionPath;
        private decimal haste = 1;
        private short[] previous;
        private short current;
        private byte address;
        private int wordsRead;
        private int taken;
        private bool overrun;
        private bool powered;
        private bool frozen;
        private bool woken;
        private bool knocked;
    }
}
