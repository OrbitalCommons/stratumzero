# SparkFun GNSS Timing Breakout ZED-F9T schematic (v10)

Original PDF: [SparkFun_GNSS_Timing-ZED-F9T_Schematic.pdf](SparkFun_GNSS_Timing-ZED-F9T_Schematic.pdf)

SHA-256: `e450ffe95f182d28d930d2d5509497e907179e9e1478f0c46ef446f179985bef`

Source: https://cdn.sparkfun.com/assets/6/c/2/5/b/SparkFun_GNSS_Timing-ZED-F9T_Schematic.pdf

Parts: ZED-F9T

Reference fixture references: the whole SparkFun breakout

Machine-extracted text; consult the original PDF for drawings, symbols and table alignment.

## Page 1

```text
                       Coplanar Waveguide Calculation:
                       Copper Thickness (1oz): 1.4mil/0.035mm
                       Board thickness: 1.6mm                                                                                                                                                                               3.3V
                       Dielectric thickness (layer 1 to 2): 0.2mm                                                                              u-blox ZED-F9T
                       Er: 4.6                                                                                                                                                                                                     Close jumper to enable
                       Polygon Isolation: 8mil/0.2032mm                                                                                                                                                                            I2C pullups on bus
                       RF Trace Width: 13.74mil/0.349mm
                       https://chemandy.com/calculators/coplanar-waveguide-with-ground-calculator.htm                          3.3V
                                                                                                                                          U3
                                                                                                                                   33*2                                   49
                                                                                                                                           VCC            RESET                                      RESET
                                                                                                                                     36                                   51
                                                                                                                        V_BACKUP           V_BKCP        EXTINT                                      EXTINT
                           LQW15ANR12J00D                                                                                                                                 52
                                                                                                                                                        EXTINT2
                                                                                                                                      2                                   44
                                                                                                                                           RF_IN         SDA/CS                                                                          SDA/CS
                                                                                                                                      7                                   45
                                                                                                                                           V_RF         SCL/CLK                                                                          SCL/SCK
          GND                                                                                                                         4                                   46
                                                                                                                                           ANT_DETECT TX_READY                                       TX_READY
                                                                                                                                      5                                   42
                                                                                                                                           ANT_OFF      TX/MISO                                      TXO/CIPO
                                                                                                        3.3V                          6
                                                                                                                                           ANT_SHORT    RX/MOSI
                                                                                                                                                                          43                         RXI/COPI
                                                                                                                                                                          47
                                                                                                                                                          D_SEL                                      D_SEL
                                                                                                                                    38
                                                                                                                                           V_USB
                 GND                                                                                                                40                                    27
                                                                    D+                                                                     USB_D+           TX2                                      TXO2
                                                                                                                                    39                                    26
                                                                    D-                                                                     USB_D-           RX2                                      RXI2

                                                                                                                                                                          19
                                                                                                                                                        GEO_FENCE_STAT                               FENCE_STAT
                                                                                                                                                                          50
                                                                                                                                                             SAFEBOOT                                SAFE
                                                                                                                                   8*20                                   53
                                                                                                                                           RSVD              TIMEPULSE                                                     PPS1_STAT
                       GND
                                                                                                                                                                          54
                                                                                                                                                            TIMEPULSE2
                                                                                                               GND GND             1*56
                                                                                                                                           GND
                                                                                                        GND                                                                                                                PPS2_STAT
                                                                                                                                          U-BLOX_ZED_F9T
                                                                                                                               GND                                                                                                      GND        GND

                                                                                                                                    7-bit unshifted I2C address: 0x42




                                                                                                                                           USB and 3.3V Regulation
                                                                                                                                                                    5V                                                                  3.3V

                                                                                            VBUS                                                                                                         IN OUT
                                                                                              D+                                                   D6
                                                                                    USB-C




                                                                                               D-
                                                                                                                                               3                4        D+                              EN                                C12
                                                                                             CC1                                                                                                                                           0.1uF
                                                                                                                                               2                5
                                                                                             CC2                                                                                                         GND NC
                                                                                            SHLD
                                                                                                                                               1                6
                                                                                             GND                                                                         D-
                                                                                                                                                                               GND      GND                                   GND       GND
                                                                                                                                                   PRTR5V0U2F
                                                                                                           GND                      GND


                                                                                                                   GND GND




                                                                        Connections
          3.3V                                                                                                                                                                         Stat LEDs
SCL/SCK
                 4
 SDA/CS
                 3
                 2                                                                                                                                                                       Cut jumper to                                                        RTC Backup
                 1                                                                                                                                                                        disable LED
                                                                                                                                                                                                                                                            3.3V
                                                                                                                                                                                         PPS1_STAT



                                                                                                                                                                                                        PPS2_STAT




          GND
                                                                 3.3V 5V
                                                                                                                                                                                3.3V                                3.3V
          3.3V                                SCL/SCK
                                                                                         1
                                             TXO/CIPO
                                                                                         2
SCL/SCK
                 4                            RXI/COPI
                                                                                         3
 SDA/CS
                 3                             SDA/CS
                                                                                         4
                 2                                RXI2
                                                                                         5
                 1                               TXO2
                                                                                         6                                                                                                                                                                               V_BACKUP                                                     No clean process
                                                                                         7
                                                                                         8
          GND                                                                            9

          3.3V
                                                                           GND                                          3.3V
                 4
SCL/SCK                                                                                                                            DTR
                 3                                                                  6                                                                                                                                                                       GND    GND
 SDA/CS                                              RESET                                                       RXI2              TXO
                 2                                                                  5
                                                       SAFE                                                     TXO2               RXI                                                                                                                                              Released under the Creative Commons
                 1                                                                  4
                                                     EXTINT                                                                        VCC                                                                                     FENCE_STAT
                                                  PPS1_STAT
                                                                                    3
                                                                                                                                   CTS                                                                                                                                              Attribution Share-Alike 4.0 License
                                                                                    2                                                                                           GND GND GND
                                                  PPS2_STAT                                                                        GND                                                                                                                                              https://creativecommons.org/licenses/by-sa/4.0/
          GND                                    FENCE_STAT
                                                                                    1

                                                                                                                        GND

                                                                                    2
                                                      TX_READY
                                                                                    1                                                                                                                                                                                               Design by:       N. Seidle
                                                         D_SEL
                                                                                                                                                                                                                                                                                                                                                         v10
```

