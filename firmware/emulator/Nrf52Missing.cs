//
// Чего не хватает модели nRF52840 в Renode, а прошивке sensorio нужно: стирание флеша (на нём память настроек),
// измерение напряжения аккумулятора и глубокий сон с пробуждением от вывода.
//
using System;
using System.Collections.Generic;
using System.Linq;

using Antmicro.Renode.Core;
using Antmicro.Renode.Logging;
using Antmicro.Renode.Peripherals.Bus;
using Antmicro.Renode.Peripherals.CPU;

namespace Antmicro.Renode.Peripherals.Miscellaneous
{
    // Контроллер флеша: сам флеш - обычная память, а стирает её этот блок.
    public class Nrf52Flash : IDoubleWordPeripheral, IKnownSize
    {
        public Nrf52Flash(IMachine machine)
        {
            this.machine = machine;
        }

        public void Reset()
        {
        }

        public uint ReadDoubleWord(long offset)
        {
            return offset == Ready || offset == ReadyNext ? 1u : 0u;
        }

        public void WriteDoubleWord(long offset, uint value)
        {
            if(offset == ErasePage)
            {
                Erase(value, PageSize);
                this.Log(LogLevel.Info, "стёрта страница 0x{0:X}", value);
            }
        }

        // Новый чип: флеш чистый, а не нулевой.
        public void Erase(ulong address, int size)
        {
            machine.SystemBus.WriteBytes(Enumerable.Repeat((byte)0xFF, size).ToArray(), address);
        }

        // Остатки чужой прошивки.
        public void Litter(ulong address, int size)
        {
            var rubbish = new byte[size];
            new Random(1).NextBytes(rubbish);
            machine.SystemBus.WriteBytes(rubbish, address);
        }

        public long Size => 0x1000;

        private const long Ready = 0x400;
        private const long ReadyNext = 0x408;
        private const long ErasePage = 0x508;
        private const int PageSize = 0x1000;

        private readonly IMachine machine;
    }

    // Глубокий сон (System OFF): гаснет всё, и сторожевой таймер тоже. Включает чип только вывод, у которого прошивка
    // настроила SENSE, и только через сброс. Забыла настроить - датчик не проснётся никогда, как и живой.
    public class Nrf52SystemOff : IPeripheral, IGPIOReceiver
    {
        public Nrf52SystemOff(IMachine machine, IBusPeripheral clock, IPeripheral watchdog, ICPU cpu, int pin)
        {
            this.machine = machine;
            this.clock = clock;
            this.watchdog = watchdog;
            this.cpu = cpu;
            this.pin = pin;
        }

        // Зовёт run.resc: пока плата собирается, шина ещё не знает про clock.
        public void Watch()
        {
            machine.SystemBus.SetHookBeforePeripheralWrite<uint>(clock, (value, offset) =>
            {
                if(offset == SystemOff && value == 1)
                {
                    Sleep();
                }
                if(offset == ForLoader)
                {
                    // И ноль тоже: кто-то стёр слово раньше, чем его прочтёт загрузчик.
                    this.Log(LogLevel.Info, "загрузчику сказано 0x{0:X}", value);
                }
                if(offset == FallsCount)
                {
                    Falls = value;
                }
                return value;
            });
            machine.SystemBus.SetHookAfterPeripheralRead<uint>(clock, (value, offset) =>
                offset == UsbStatus ? (OnCharger ? 1u : 0u) : offset == FallsCount ? Falls : value);
        }

        // Сколько раз подряд прошивка не прожила и минуты: этот байт чипа переживает сброс.
        public uint Falls { get; set; }

        // Воткнут ли датчик в USB.
        public bool OnCharger { get; set; }

        // Процессор снимает с паузы макрос reset в run.resc: сперва ему надо сказать, где прошивка.
        public void Reset()
        {
            asleep = false;
        }

        public void OnGPIO(int number, bool value)
        {
            level = value;
            WakeIfAsked();
        }

        private void Sleep()
        {
            this.Log(LogLevel.Info, "чип выключен на {0:F1} с", machine.ElapsedVirtualTime.TimeElapsed.TotalSeconds);
            watchdog.Reset();
            cpu.IsHalted = true;
            asleep = true;
            WakeIfAsked();
        }

        private void WakeIfAsked()
        {
            if(!asleep || !level)
            {
                return;
            }
            var sense = (machine.SystemBus.ReadDoubleWord(PinSettings + 4 * (ulong)pin) >> 16) & 3;
            if(sense != SenseHigh)
            {
                this.Log(LogLevel.Error, "вывод {0} поднялся, а будить чип не настроен", pin);
                return;
            }
            asleep = false;
            this.Log(LogLevel.Info, "чип разбужен на {0:F1} с", machine.ElapsedVirtualTime.TimeElapsed.TotalSeconds);
            machine.RequestReset();
        }

        private const long SystemOff = 0x500;
        private const long UsbStatus = 0x438;
        private const long ForLoader = 0x51C;
        private const long FallsCount = 0x520;
        private const ulong PinSettings = 0x50000700;
        private const uint SenseHigh = 2;

        private readonly IMachine machine;
        private readonly IBusPeripheral clock;
        private readonly IPeripheral watchdog;
        private readonly ICPU cpu;
        private readonly int pin;
        private bool asleep;
        private bool level;
    }

    // АЦП: на любой вопрос отвечает напряжением аккумулятора, поделённым на пять (вход VDDHDIV5).
    public class Nrf52Adc : IDoubleWordPeripheral, IKnownSize
    {
        public Nrf52Adc(IMachine machine)
        {
            this.machine = machine;
            IRQ = new GPIO();
        }

        public void Reset()
        {
            registers.Clear();
            enabled = 0;
            Update();
        }

        public uint ReadDoubleWord(long offset)
        {
            return offset == InterruptEnable || offset == InterruptSet || offset == InterruptClear ? enabled : Get(offset);
        }

        public void WriteDoubleWord(long offset, uint value)
        {
            switch(offset)
            {
            case Start:
                registers[ResultAmount] = 0;
                Raise(Started);
                break;
            case Sample:
                TakeSample();
                break;
            case Stop:
                Raise(Stopped);
                break;
            case Calibrate:
                Raise(Calibrated);
                break;
            case InterruptEnable:
                enabled = value;
                break;
            case InterruptSet:
                enabled |= value;
                break;
            case InterruptClear:
                enabled &= ~value;
                break;
            default:
                registers[offset] = value;
                break;
            }
            Update();
        }

        public int Millivolts { get; set; } = 3900;

        public GPIO IRQ { get; }

        public long Size => 0x1000;

        private void TakeSample()
        {
            for(var channel = 0; channel < 8; channel++)
            {
                if(Get(ChannelInput + channel * 0x10) == 0)
                {
                    continue;
                }
                var gain = Gains[(Get(ChannelConfig + channel * 0x10) >> 8) & 7];
                var bits = 8 + 2 * (int)Get(Resolution);
                var code = (short)Math.Min((1 << bits) - 1, Math.Round(Millivolts / 5.0 * gain / 600 * (1 << bits)));
                machine.SystemBus.WriteWord(Get(ResultPointer) + 2 * Get(ResultAmount), (ushort)code);
                registers[ResultAmount] = Get(ResultAmount) + 1;
                Raise(Done);
                Raise(ResultDone);
            }
            if(Get(ResultAmount) >= Get(ResultMaximum))
            {
                Raise(End);
            }
        }

        private uint Get(long offset) => registers.TryGetValue(offset, out var value) ? value : 0;

        private void Raise(long happened)
        {
            registers[happened] = 1;
        }

        private void Update()
        {
            var wanted = false;
            for(var bit = 0; bit < 6; bit++)
            {
                wanted |= (enabled & (1u << bit)) != 0 && Get(Started + bit * 4) != 0;
            }
            IRQ.Set(wanted);
        }

        private const long Start = 0x000;
        private const long Sample = 0x004;
        private const long Stop = 0x008;
        private const long Calibrate = 0x00C;
        private const long Started = 0x100;
        private const long End = 0x104;
        private const long Done = 0x108;
        private const long ResultDone = 0x10C;
        private const long Calibrated = 0x110;
        private const long Stopped = 0x114;
        private const long InterruptEnable = 0x300;
        private const long InterruptSet = 0x304;
        private const long InterruptClear = 0x308;
        private const long ChannelInput = 0x510;
        private const long ChannelConfig = 0x518;
        private const long Resolution = 0x5F0;
        private const long ResultPointer = 0x62C;
        private const long ResultMaximum = 0x630;
        private const long ResultAmount = 0x634;

        private static readonly double[] Gains = { 1.0 / 6, 1.0 / 5, 1.0 / 4, 1.0 / 3, 1.0 / 2, 1, 2, 4 };

        private readonly IMachine machine;
        private readonly Dictionary<long, uint> registers = new Dictionary<long, uint>();
        private uint enabled;
    }
}
