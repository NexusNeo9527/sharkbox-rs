pub mod brb02;
pub mod frame;

pub use brb02::{
    build_long_packet_frames, build_screensaver_upload, encode_rgba_to_rgb565_be, CommandId,
    CoolingConfig, CurvePoint, DecorativeLightConfig, GearLightConfig, LcdMetricKind, LcdShowItem,
    Request, Response, RgbEffectConfig, RgbMode, ScreensaverImageInfo, SystemInfoItem,
    SystemInfoKind, LCD_DEFAULT_SLOT_X, LCD_DEFAULT_SLOT_Y, LCD_IMAGE_BYTE_LEN, LCD_SCREEN_HEIGHT,
    LCD_SCREEN_WIDTH, LONG_FRAME_HEADER, LONG_FRAME_MAX_CHUNK,
};
pub use frame::{
    compute_checksum, compute_crc16_xmodem, compute_rx_crc_lo, is_valid_frame_checksum, Frame,
    FrameDecoder, ProtocolError, FRAME_HEADER, MIN_FRAME_LEN,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disassembly_verified_requests() {
        assert_eq!(
            Request::GetFirmwareVersion.encode().unwrap(),
            vec![0xA5, 0x04, 0x01, 0xAA]
        );
        assert_eq!(
            Request::GetRgbLightingSwitch.encode().unwrap(),
            vec![0xA5, 0x04, 0x11, 0xBA]
        );
        assert_eq!(
            Request::GetCurRgbLightingEffects.encode().unwrap(),
            vec![0xA5, 0x04, 0x13, 0xBC]
        );
        assert_eq!(
            Request::GetCoolingSource.encode().unwrap(),
            vec![0xA5, 0x04, 0x23, 0xCC]
        );
        assert_eq!(
            Request::GetCurCoolingConfig.encode().unwrap(),
            vec![0xA5, 0x04, 0x25, 0xCE]
        );
        assert_eq!(
            Request::GetLcdScreenSwitch.encode().unwrap(),
            vec![0xA5, 0x04, 0xC1, 0x6A]
        );
        assert_eq!(
            Request::RestoreFactorySettings.encode().unwrap(),
            vec![0xA5, 0x04, 0xF0, 0x99]
        );
    }

    #[test]
    fn live_captured_brb02_v303_responses() {
        let cases: &[(&[u8], Response)] = &[
            (
                &[0xA5, 0x09, 0x01, 0x33, 0x2E, 0x30, 0x2E, 0x33, 0x6F],
                Response::FirmwareVersion("3.0.3".into()),
            ),
            (
                &[0xA5, 0x07, 0x06, 0x46, 0x05, 0x01, 0xFE],
                Response::Heartbeat {
                    rpm: 1350,
                    status: Some(1),
                },
            ),
            (
                &[0xA5, 0x09, 0x25, 0x00, 0x00, 0x01, 0xB0, 0x04, 0x2B],
                Response::CoolingConfig(CoolingConfig::Fixed {
                    flag: 0,
                    gear: 1,
                    rpm: 1200,
                }),
            ),
            (
                &[0xA5, 0x05, 0x23, 0x00, 0x76],
                Response::CoolingSource(0),
            ),
            (
                &[0xA5, 0x05, 0x11, 0x00, 0x81],
                Response::RgbSwitch(false),
            ),
            (
                &[
                    0xA5, 0x0C, 0x13, 0x11, 0xBE, 0x0A, 0x50, 0x0A, 0xFF, 0x00, 0x00, 0x79,
                ],
                Response::RgbEffect(RgbEffectConfig {
                    mode: 1,
                    sub_mode: 1,
                    param: 0x0ABE,
                    brightness: 80,
                    speed: 10,
                    r: 0xFF,
                    g: 0x00,
                    b: 0x00,
                }),
            ),
            (&[0xA5, 0x05, 0xC1, 0x01, 0x87], Response::LcdSwitch(true)),
            (
                &[0xA5, 0x09, 0x26, 0x00, 0x00, 0x01, 0xB0, 0x04, 0xCB],
                Response::CoolingConfig(CoolingConfig::Fixed {
                    flag: 0,
                    gear: 1,
                    rpm: 1200,
                }),
            ),
            (
                &[
                    0xA5, 0x13, 0x26, 0x00, 0x01, 0x01, 0x14, 0xB0, 0x04, 0x28, 0xE8, 0x05, 0x3C,
                    0x56, 0x08, 0x50, 0xC4, 0x0A, 0xC8,
                ],
                Response::CoolingConfig(CoolingConfig::SmartCurve {
                    flag: 0,
                    is_smart: 1,
                    gear: 1,
                    points: [
                        CurvePoint {
                            temp_c: 20,
                            rpm: 1200,
                        },
                        CurvePoint {
                            temp_c: 40,
                            rpm: 1512,
                        },
                        CurvePoint {
                            temp_c: 60,
                            rpm: 2134,
                        },
                        CurvePoint {
                            temp_c: 80,
                            rpm: 2756,
                        },
                    ],
                }),
            ),
        ];

        for (raw, expected) in cases {
            let frame = Frame::decode(raw).expect("valid live frame");
            let decoded = Response::from_frame(frame).expect("valid response decode");
            assert_eq!(&decoded, expected, "mismatch for raw={raw:02X?}");
        }
    }

    #[test]
    fn decoder_handles_padded_heartbeat_fragmentation_and_garbage() {
        let f1 = Request::GetFirmwareVersion.encode().unwrap();
        let mut hb = vec![0xA5, 0x07, 0x06, 0x46, 0x05, 0x01, 0xFE];
        hb.resize(64, 0x00);

        let mut stream = vec![0xFF, 0xA5, 0x02, 0x00]; // noise + bogus short header
        stream.extend_from_slice(&f1);
        stream.extend_from_slice(&hb);

        let mut dec = FrameDecoder::new();
        let mut out = Vec::new();
        for chunk in stream.chunks(5) {
            out.extend(dec.push(chunk));
        }

        assert_eq!(out.len(), 2);
        assert_eq!(out[0].cmd, 0x01);
        assert_eq!(
            Response::from_frame(out[1].clone()).unwrap(),
            Response::Heartbeat {
                rpm: 1350,
                status: Some(1),
            }
        );
        assert_eq!(dec.buffered_len(), 0);
        // Zero padding after heartbeat should not be reported as dropped bytes
        assert_eq!(dec.take_dropped_bytes(), vec![0xFF, 0xA5, 0x02, 0x00]);
    }

    #[test]
    fn cooling_config_roundtrip() {
        let smart = CoolingConfig::SmartCurve {
            flag: 0,
            is_smart: 1,
            gear: 1,
            points: [
                CurvePoint {
                    temp_c: 20,
                    rpm: 1200,
                },
                CurvePoint {
                    temp_c: 40,
                    rpm: 1512,
                },
                CurvePoint {
                    temp_c: 60,
                    rpm: 2134,
                },
                CurvePoint {
                    temp_c: 80,
                    rpm: 2756,
                },
            ],
        };
        let enc = Request::SetCoolingConfig(smart.clone()).encode().unwrap();
        assert_eq!(enc.len(), 19);
        assert_eq!(
            &enc[3..18],
            &[
                0x00, 0x01, 0x01, 0x14, 0xB0, 0x04, 0x28, 0xE8, 0x05, 0x3C, 0x56, 0x08, 0x50, 0xC4,
                0x0A
            ]
        );
        let mut rsp = enc;
        rsp[2] = 0x26;
        let n = rsp.len();
        rsp[n - 1] = compute_rx_crc_lo(&rsp[..n - 1]);
        assert_eq!(
            Response::from_frame(Frame::decode(&rsp).unwrap()).unwrap(),
            Response::CoolingConfig(smart)
        );
    }

    #[test]
    fn get_any_cooling_and_rgb_requests() {
        let c = Request::GetAnyCoolingConfig {
            is_smart: 1,
            gear: 3,
        }
        .encode()
        .unwrap();
        assert_eq!(
            c,
            vec![
                0xA5,
                0x06,
                0x26,
                0x01,
                0x03,
                compute_checksum(&[0xA5, 0x06, 0x26, 0x01, 0x03])
            ]
        );

        let r = Request::GetAnyRgbLightingEffects {
            mode: 2,
            sub_mode: 1,
        }
        .encode()
        .unwrap();
        assert_eq!(
            r,
            vec![
                0xA5,
                0x05,
                0x14,
                0x12,
                compute_checksum(&[0xA5, 0x05, 0x14, 0x12])
            ]
        );
    }

    #[test]
    fn write_switch_responses_decode_as_ack() {
        for cmd in [0x10u8, 0x20u8, 0xC0u8] {
            let f = Frame::new(cmd, vec![0x00]);
            assert_eq!(
                Response::from_frame(f).unwrap(),
                Response::Ack { cmd, status: 0 }
            );
        }
        // Read commands still decode as booleans
        assert_eq!(
            Response::from_frame(Frame::new(0xC1, vec![0x01])).unwrap(),
            Response::LcdSwitch(true)
        );
        assert_eq!(
            Response::from_frame(Frame::new(0x11, vec![0x00])).unwrap(),
            Response::RgbSwitch(false)
        );
    }

    #[test]
    fn issue_system_snapshot_encoding() {
        let req = Request::issue_system_snapshot(65, 42, 72, 95, 58, 33, 14, 30);
        let enc = req.encode().unwrap();
        // header(1) + len(1) + cmd(1) + count(1) + 7*3(21) + checksum(1) = 26 bytes
        assert_eq!(enc.len(), 26);
        assert_eq!(enc[0], 0xA5);
        assert_eq!(enc[1], 26);
        assert_eq!(enc[2], 0x07);
        assert_eq!(enc[3], 7);
        // First item: CpuTemp(0) = 65
        assert_eq!(&enc[4..7], &[0, 65, 0]);
        // Last item: TimeMinutes(7) = 14*60 + 30 = 870 = 0x0366
        assert_eq!(&enc[22..25], &[7, 0x66, 0x03]);
        assert_eq!(enc[25], compute_checksum(&enc[..25]));
    }

    #[test]
    fn brb03_decorative_and_gear_light_roundtrip() {
        let deco = DecorativeLightConfig {
            zone: 1,
            mode: 2,
            sub_mode: 3,
            extra: 1,
            brightness: 80,
            param: 0x0123,
            speed: 40,
            r: 0x10,
            g: 0xD9,
            b: 0x98,
        };
        let enc_deco = Request::SetDecorativeLight(deco.clone()).encode().unwrap();
        assert_eq!(enc_deco.len(), 13);
        assert_eq!(enc_deco[0], 0xA5);
        assert_eq!(enc_deco[1], 13);
        assert_eq!(enc_deco[2], 0x17);
        // packed = (2 & 0x03) | ((3 & 0x07) << 2) | ((1 & 0x07) << 5) = 2 | 12 | 32 = 46 (0x2E)
        assert_eq!(enc_deco[3..12], [1, 0x2E, 80, 0x23, 0x01, 40, 0x10, 0xD9, 0x98]);
        assert_eq!(enc_deco[12], compute_checksum(&enc_deco[..12]));

        let mut rsp_deco = enc_deco.clone();
        rsp_deco[2] = 0x29;
        rsp_deco[12] = compute_rx_crc_lo(&rsp_deco[..12]);
        assert_eq!(
            Response::from_frame(Frame::decode(&rsp_deco).unwrap()).unwrap(),
            Response::DecorativeLight(deco.clone())
        );

        let get_deco = Request::GetDecorativeLight {
            zone: 1,
            mode: 2,
            sub_mode: 3,
        }
        .encode()
        .unwrap();
        assert_eq!(get_deco.len(), 6);
        assert_eq!(&get_deco[..5], &[0xA5, 0x06, 0x18, 0x01, 0x0E]);
        assert_eq!(get_deco[5], compute_checksum(&get_deco[..5]));

        let get_cur_deco = Request::GetCurDecorativeLight.encode().unwrap();
        assert_eq!(get_cur_deco, vec![0xA5, 0x04, 0x29, compute_checksum(&[0xA5, 0x04, 0x29])]);

        let gear = GearLightConfig {
            gear: 3,
            mode: 1,
            brightness: 90,
            param: 0x0456,
            r: 0xFF,
            g: 0x80,
            b: 0x00,
        };
        let enc_gear = Request::SetGearLight(gear.clone()).encode().unwrap();
        assert_eq!(enc_gear.len(), 12);
        assert_eq!(enc_gear[0], 0xA5);
        assert_eq!(enc_gear[1], 12);
        assert_eq!(enc_gear[2], 0x19);
        assert_eq!(enc_gear[3..11], [3, 1, 90, 0x56, 0x04, 0xFF, 0x80, 0x00]);
        assert_eq!(enc_gear[11], compute_checksum(&enc_gear[..11]));

        let mut rsp_gear = enc_gear.clone();
        rsp_gear[2] = 0x28;
        rsp_gear[11] = compute_rx_crc_lo(&rsp_gear[..11]);
        assert_eq!(
            Response::from_frame(Frame::decode(&rsp_gear).unwrap()).unwrap(),
            Response::GearLight(gear)
        );

        let get_gear = Request::GetGearLight { gear: 3, mode: 1 }.encode().unwrap();
        assert_eq!(get_gear.len(), 6);
        assert_eq!(&get_gear[..5], &[0xA5, 0x06, 0x28, 0x03, 0x01]);
        assert_eq!(get_gear[5], compute_checksum(&get_gear[..5]));

        // 0xC2 write ACK
        assert_eq!(
            Response::from_frame(Frame::new(0xC2, vec![0x00])).unwrap(),
            Response::Ack { cmd: 0xC2, status: 0 }
        );
    }

    #[test]
    fn set_lcd_show_pos_official_default_encoding() {
        let req = Request::set_lcd_slots(
            0x00,
            &[
                LcdMetricKind::CpuTemp,
                LcdMetricKind::CpuLoad,
                LcdMetricKind::TimeMinutes,
            ],
        );
        let enc = req.encode().unwrap();
        let expected_body: [u8; 18] = [
            0xA5, 0x13, 0xC2, 0x00, 0x00, 0x03, // hdr, len(19), cmd, 0x00, flag, count
            0x00, 0x0A, 0x00, 0x64, // CpuTemp at (10, 100)
            0x01, 0x8F, 0x00, 0x64, // CpuLoad at (143, 100)
            0x07, 0x14, 0x01, 0x64, // TimeMinutes at (276, 100)
        ];
        assert_eq!(enc.len(), 19);
        assert_eq!(&enc[..18], &expected_body);
        assert_eq!(enc[18], compute_checksum(&expected_body));
        assert_eq!(LcdMetricKind::from_u8(4), Some(LcdMetricKind::FanRpm));
        assert_eq!(LcdMetricKind::from_u8(99), None);
    }

    #[test]
    fn audio_spectrum_and_screensaver_upload_encoding() {
        let audio = Request::IssueAudioSpectrumLevel(75).encode().unwrap();
        assert_eq!(audio, vec![0xA5, 0x05, 0x15, 75, compute_checksum(&[0xA5, 0x05, 0x15, 75])]);

        // Pure red (255,0,0), pure green (0,255,0), pure blue (0,0,255) -> RGB565 BE
        let rgba = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255];
        let rgb565 = encode_rgba_to_rgb565_be(&rgba).unwrap();
        assert_eq!(rgb565, vec![0xF8, 0x00, 0x07, 0xE0, 0x00, 0x1F]);

        // Long packet chunking across 3 frames (58 + 58 + 4 = 120 bytes)
        let payload: Vec<u8> = (0..120u8).collect();
        let (info, frames) = build_screensaver_upload(42, &payload, 1);
        assert_eq!(info.image_id, 42);
        assert_eq!(info.file_size, 120);
        assert_eq!(info.slot, 1);
        assert_eq!(info.crc16, compute_crc16_xmodem(&payload));
        assert_eq!(frames.len(), 3);

        // Frame 0: header 0xA4, len 64, seq = 0x8003 (start bit set, countdown=3), cmd 0xC6
        assert_eq!(frames[0][0], LONG_FRAME_HEADER);
        assert_eq!(frames[0][1], 64);
        assert_eq!(u16::from_le_bytes([frames[0][2], frames[0][3]]), 0x8003);
        assert_eq!(frames[0][4], 0xC6);
        assert_eq!(&frames[0][5..63], &payload[0..58]);
        assert_eq!(frames[0][63], compute_checksum(&frames[0][..63]));

        // Frame 1: countdown=2 (no start bit)
        assert_eq!(frames[1][1], 64);
        assert_eq!(u16::from_le_bytes([frames[1][2], frames[1][3]]), 2);

        // Frame 2: len 10 (6 + 4), countdown=1
        assert_eq!(frames[2].len(), 10);
        assert_eq!(frames[2][1], 10);
        assert_eq!(u16::from_le_bytes([frames[2][2], frames[2][3]]), 1);
        assert_eq!(&frames[2][5..9], &payload[116..120]);
        assert_eq!(frames[2][9], compute_checksum(&frames[2][..9]));

        // Metadata 0xC4 / 0xC5 roundtrip & 0xC6 ACK
        let c4 = Request::SetScreensaverImageInfo(info.clone()).encode().unwrap();
        assert_eq!(c4.len(), 15);
        assert_eq!(c4[2], 0xC4);
        let mut c5 = c4.clone();
        c5[2] = 0xC5;
        c5[14] = compute_rx_crc_lo(&c5[..14]);
        assert_eq!(
            Response::from_frame(Frame::decode(&c5).unwrap()).unwrap(),
            Response::ScreensaverImageInfo(info)
        );
        assert_eq!(
            Response::from_frame(Frame::new(0xC6, vec![0x00])).unwrap(),
            Response::Ack { cmd: 0xC6, status: 0 }
        );
    }
}
