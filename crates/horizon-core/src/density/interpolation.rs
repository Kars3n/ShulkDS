use super::*;

/// Linear `UpscaleFunction` interpolation over a coarse density grid. Scalar
/// and volume queries retain vanilla's distinct floating-point paths and child
/// bulk calls.
#[derive(Clone, Debug)]
pub struct InterpolatedSampler {
    input: Arc<dyn DensitySampler>,
    cell_size: [i32; 3],
    inverse: [f32; 3],
}
impl InterpolatedSampler {
    pub fn new(
        input: Arc<dyn DensitySampler>,
        cell_size_xz: i32,
        cell_size_y: i32,
    ) -> Result<Self, SampleError> {
        Self::new_axes(input, [cell_size_xz, cell_size_y, cell_size_xz])
    }

    pub fn new_axes(
        input: Arc<dyn DensitySampler>,
        cell_size: [i32; 3],
    ) -> Result<Self, SampleError> {
        if cell_size.iter().any(|&size| size <= 0) {
            return Err(DensityError::NonpositiveSteps.into());
        }
        Ok(Self {
            input,
            cell_size,
            inverse: cell_size.map(|size| 1.0 / size as f32),
        })
    }

    fn sample_corners(&self, remainder: [i32; 3], corners: &[f32]) -> f32 {
        let alpha: [f32; 3] =
            std::array::from_fn(|i| remainder[i] as f32 / self.cell_size[i] as f32);
        // `PolymorphicUpscaler.upscaleValue` blends X, then Z, then Y.
        let x00 = lerp(alpha[0], corners[0], corners[4]);
        let x10 = lerp(alpha[0], corners[1], corners[5]);
        let x01 = lerp(alpha[0], corners[2], corners[6]);
        let x11 = lerp(alpha[0], corners[3], corners[7]);
        let z0 = lerp(alpha[2], x00, x01);
        let z1 = lerp(alpha[2], x10, x11);
        lerp(alpha[1], z0, z1)
    }

    fn sample_block_volume(
        &self,
        context: &mut SamplerContext,
        output: &mut [f32],
        volume: DensityVolume,
        aligned: [bool; 3],
    ) -> Result<(), SampleError> {
        let minimum = volume.minimum();
        let maximum = volume.maximum();
        let first: [i32; 3] = std::array::from_fn(|i| minimum[i].div_euclid(self.cell_size[i]));
        let counts: [i32; 3] = std::array::from_fn(|i| {
            maximum[i]
                .div_euclid(self.cell_size[i])
                .wrapping_sub(first[i])
                .wrapping_add(1)
        });
        let sizes = std::array::from_fn(|i| {
            counts[i].wrapping_add(i32::from(maximum[i].rem_euclid(self.cell_size[i]) != 0))
        });
        let coarse = DensityVolume::new(
            sizes,
            std::array::from_fn(|i| first[i].wrapping_mul(self.cell_size[i])),
            self.cell_size,
        )?;
        context.with_buffer(coarse.size(), |context, samples| {
            self.input.sample_volume(context, samples, coarse)?;
            for z in 0..counts[2] {
                for x in 0..counts[0] {
                    for y in 0..counts[1] {
                        let cell = [x as usize, y as usize, z as usize];
                        let corners = std::array::from_fn(|corner| {
                            let position = std::array::from_fn(|axis| {
                                (cell[axis] + ((corner >> axis) & 1)).min(coarse.sizes()[axis] - 1)
                            });
                            samples[coarse.index(position).unwrap()]
                        });
                        self.fill_cell(output, volume, coarse, cell, corners, aligned)?;
                    }
                }
            }
            Ok(())
        })
    }

    fn fill_cell(
        &self,
        output: &mut [f32],
        volume: DensityVolume,
        coarse: DensityVolume,
        cell: [usize; 3],
        corners: [f32; 8],
        aligned: [bool; 3],
    ) -> Result<(), SampleError> {
        let offset: [i32; 3] = std::array::from_fn(|i| {
            coarse.minimum()[i]
                .wrapping_add((cell[i] as i32).wrapping_mul(self.cell_size[i]))
                .wrapping_sub(volume.minimum()[i])
        });
        let start = offset.map(|offset| offset.wrapping_neg().max(0));
        let end: [i32; 3] = std::array::from_fn(|i| {
            self.cell_size[i]
                .min((volume.sizes()[i] as i32).wrapping_sub(offset[i]))
                .wrapping_sub(1)
        });
        if end[1] < start[1] {
            return Ok(());
        }
        let length = (end[1] - start[1] + 1) as usize;
        let output_len = output.len();
        for z in start[2]..=end[2] {
            let alpha_z = z as f32 / self.cell_size[2] as f32;
            let column = |x: i32| {
                let alpha_x = x as f32 / self.cell_size[0] as f32;
                // Along an exactly aligned axis every output point is a
                // lattice vertex: vanilla's corner volume steps along the
                // output points themselves, so the near corner is taken
                // exactly and the far corner (which may not even be sampled
                // in vanilla) never poisons the result through 0 * inf.
                let (near_low, near_high, far_low, far_high) = if aligned[0] && x == 0 {
                    (corners[0], corners[2], corners[4], corners[6])
                } else {
                    (
                        lerp(alpha_x, corners[0], corners[1]),
                        lerp(alpha_x, corners[2], corners[3]),
                        lerp(alpha_x, corners[4], corners[5]),
                        lerp(alpha_x, corners[6], corners[7]),
                    )
                };
                // Bulk Z evaluation is affine from the near layer when the
                // Y plan in effect is exactly aligned (the delegate's
                // modeY is then NEAREST_NEIGHBOR, selecting its affine
                // single-Y-layer loop), except when the coarse grid has a
                // single Z sample: there the far corner is the clamped
                // duplicate of the near one and the coefficient blend
                // (which keeps a -0.0 near value) applies. Along an
                // aligned Z axis the near layer is taken exactly at
                // lattice points. `aligned` holds the plans in effect
                // for this evaluation (the output volume's plans in the
                // direct dense evaluation, the dense volume's in the
                // fallback), matching the delegate's modeY either way.
                let y_aligned = aligned[1];
                let (low, high) = if aligned[2] && z == 0 {
                    (near_low, near_high)
                } else if !y_aligned || (z == 0 && coarse.sizes()[2] == 1) {
                    (
                        lerp(alpha_z, near_low, far_low),
                        lerp(alpha_z, near_high, far_high),
                    )
                } else {
                    let inv_z = 1.0 / self.cell_size[2] as f32;
                    (
                        near_low + (far_low - near_low) * inv_z * z as f32,
                        near_high + (far_high - near_high) * inv_z * z as f32,
                    )
                };
                let increment = (high - low) * self.inverse[1];
                let index = volume
                    .index([
                        offset[0].wrapping_add(x) as usize,
                        offset[1].wrapping_add(start[1]) as usize,
                        offset[2].wrapping_add(z) as usize,
                    ])
                    .filter(|index| {
                        index
                            .checked_add(length)
                            .is_some_and(|end| end <= output_len)
                    });
                (index, low, increment)
            };
            // A row four columns wide (a whole cell) runs its columns' independent
            // Y evaluations side by side.
            if end[0] - start[0] == 3 {
                let columns: [_; 4] = std::array::from_fn(|i| column(start[0] + i as i32));
                if let Some(rows) = four_columns(output, columns.map(|(index, ..)| index), length) {
                    let lows = columns.map(|(_, low, _)| low);
                    let increments = columns.map(|(.., increment)| increment);
                    let [a, b, c, d] = rows;
                    for y in 0..length {
                        let local_y = (start[1] + y as i32) as f32;
                        [a[y], b[y], c[y], d[y]] = std::array::from_fn(|lane| {
                            if aligned[1] && local_y == 0.0 {
                                lows[lane]
                            } else {
                                lows[lane] + increments[lane] * local_y
                            }
                        });
                    }
                    continue;
                }
            }
            for x in start[0]..=end[0] {
                let (index, low, increment) = column(x);
                let index = index.ok_or(DensityError::VolumeTooLarge)?;
                for (y, output) in output[index..index + length].iter_mut().enumerate() {
                    let local_y = (start[1] + y as i32) as f32;
                    *output = if aligned[1] && local_y == 0.0 {
                        low
                    } else {
                        low + increment * local_y
                    };
                }
            }
        }
        Ok(())
    }
}

/// Four disjoint `length`-long column slices of `output` at ascending `starts`, if
/// every start was valid and the columns do not overlap.
fn four_columns(
    output: &mut [f32],
    starts: [Option<usize>; 4],
    length: usize,
) -> Option<[&mut [f32]; 4]> {
    let [a, b, c, d] = starts;
    let [a, b, c, d] = [a?, b?, c?, d?];
    if b.checked_sub(a)? < length || c.checked_sub(b)? < length || d.checked_sub(c)? < length {
        return None;
    }
    let (first, rest) = output.get_mut(a..)?.split_at_mut(b - a);
    let (second, rest) = rest.split_at_mut(c - b);
    let (third, fourth) = rest.split_at_mut(d - c);
    Some([
        &mut first[..length],
        &mut second[..length],
        &mut third[..length],
        fourth.get_mut(..length)?,
    ])
}

fn lerp(alpha: f32, first: f32, second: f32) -> f32 {
    (1.0 - alpha) * first + alpha * second
}
impl DensitySampler for InterpolatedSampler {
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        let remainder: [i32; 3] =
            std::array::from_fn(|i| position[i].rem_euclid(self.cell_size[i]));
        if remainder == [0; 3] {
            return self.input.sample_value(context, position);
        }
        let volume = DensityVolume::new(
            [2; 3],
            std::array::from_fn(|i| position[i].wrapping_sub(remainder[i])),
            self.cell_size,
        )?;
        context.with_buffer(8, |context, corners| {
            self.input.sample_volume(context, corners, volume)?;
            Ok(self.sample_corners(remainder, corners))
        })
    }
    /// `UpscaleFunction.Sampler.sampleVolume`: the block volume sampled densely
    /// through the last selected sample, then the strided samples picked out.
    fn sample_volume(
        &self,
        context: &mut SamplerContext,
        output: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        check_buffer(output, volume)?;
        // Vanilla's exactly-aligned plans: the effective step (the cell size
        // on a single-sample axis) and the minimum are multiples of the cell
        // size, so every output sample is a lattice vertex and the input is
        // sampled directly into the output buffer.
        let aligned: [bool; 3] = std::array::from_fn(|i| {
            let step = if volume.sizes()[i] == 1 {
                self.cell_size[i]
            } else {
                volume.steps()[i]
            };
            step % self.cell_size[i] == 0 && volume.minimum()[i].rem_euclid(self.cell_size[i]) == 0
        });
        if aligned.iter().all(|&a| a) {
            return self.input.sample_volume(context, output, volume);
        }
        if context.sparse {
            return visit(volume, |index, position| {
                output[index] = self.sample_value(context, position)?;
                Ok(())
            });
        }
        if volume.steps() == [1; 3] {
            return self.sample_block_volume(context, output, volume, aligned);
        }
        // The reference evaluates the complete block-resolution bounding volume
        // through the last selected sample before selecting strided samples.
        let dense = DensityVolume::new(
            std::array::from_fn(|i| {
                (volume.sizes()[i] as i32 - 1)
                    .wrapping_mul(volume.steps()[i])
                    .wrapping_add(1)
            }),
            volume.minimum(),
            [1; 3],
        )?;
        // Vanilla's fallback (some axis plan null) re-plans over the dense
        // corner volume, so alignment there follows the dense volume; the
        // direct path keeps the output volume's plans. `planUpsample`
        // nulls an unaligned axis when the cell size is not a multiple of
        // the effective step, and also when the minimum's offset within
        // its cell is not a multiple of the step (unless the step is 1
        // or the axis has a single sample).
        let fallback = (0..3).any(|i| {
            let step = if volume.sizes()[i] == 1 {
                self.cell_size[i]
            } else {
                volume.steps()[i]
            };
            !aligned[i]
                && (self.cell_size[i] % step != 0
                    || (volume.sizes()[i] != 1
                        && step != 1
                        && volume.minimum()[i].rem_euclid(self.cell_size[i]) % step != 0))
        });
        let aligned = if fallback {
            std::array::from_fn(|i| {
                let step = if dense.sizes()[i] == 1 {
                    self.cell_size[i]
                } else {
                    dense.steps()[i]
                };
                step % self.cell_size[i] == 0
                    && dense.minimum()[i].rem_euclid(self.cell_size[i]) == 0
            })
        } else {
            aligned
        };
        context.with_buffer(dense.size(), |context, samples| {
            self.sample_block_volume(context, samples, dense, aligned)?;
            let [sx, sy, sz] = volume.sizes();
            for z in 0..sz {
                for x in 0..sx {
                    for y in 0..sy {
                        let source = dense.index(std::array::from_fn(|i| {
                            [x, y, z][i] * volume.steps()[i] as usize
                        }));
                        output[(z + x * sz) * sy + y] = samples[source.unwrap()];
                    }
                }
            }
            Ok(())
        })
    }
}
