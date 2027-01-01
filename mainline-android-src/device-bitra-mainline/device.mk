#
# SPDX-FileCopyrightText: The LineageOS Project
# SPDX-License-Identifier: Apache-2.0
#

LOCAL_DEVICE := device/realme/bitra-mainline

PRODUCT_SHIPPING_API_LEVEL := 36
PRODUCT_USE_DYNAMIC_PARTITIONS := true
PRODUCT_BUILD_SUPER_PARTITION := true
PRODUCT_CHARACTERISTICS := nosdcard

PRODUCT_SOONG_NAMESPACES += $(LOCAL_DEVICE)

$(call inherit-product, frameworks/native/build/phone-xhdpi-6144-dalvik-heap.mk)

PRODUCT_AAPT_CONFIG := normal
PRODUCT_AAPT_PREF_CONFIG := xxhdpi

# ---------------------------------------------------------------------------
# Init, fstab, ueventd
# ---------------------------------------------------------------------------
PRODUCT_PACKAGES += \
    fstab.bitra \
    fstab.bitra.ramdisk \
    init.bitra.rc \
    init.bitra.usb.rc \
    ueventd.bitra.rc

# ---------------------------------------------------------------------------
# Graphics: minigbm (msm) + drm_hwcomposer + Mesa freedreno/turnip
# ---------------------------------------------------------------------------
$(call soong_config_set,minigbm,platform,msm)

PRODUCT_PACKAGES += \
    android.hardware.composer.hwc3-service.drm \
    android.hardware.graphics.allocator-service.minigbm \
    gralloc.minigbm \
    mapper.minigbm

# Mesa comes as prebuilts made by android/scripts/build_mesa.py. Without them the image
# falls back to ANGLE on SwiftShader (CPU), which boots but is slow.
BITRA_MESA_LIB := $(LOCAL_DEVICE)/mesa/prebuilt/lib64
BITRA_HAVE_MESA := $(if $(wildcard $(BITRA_MESA_LIB)/libgallium_dri.so),$(if $(wildcard $(BITRA_MESA_LIB)/vulkan.freedreno.so),true))
$(call soong_config_set_bool,bitra_ml,have_mesa,$(if $(BITRA_HAVE_MESA),true,false))

ifeq ($(BITRA_HAVE_MESA),true)
PRODUCT_PACKAGES += \
    bitra_libEGL_mesa \
    bitra_libGLESv1_CM_mesa \
    bitra_libGLESv2_mesa \
    bitra_libgallium_dri \
    bitra_vulkan.freedreno
PRODUCT_VENDOR_PROPERTIES += \
    ro.hardware.egl=mesa \
    ro.hardware.vulkan=freedreno
else
$(warning bitra-mainline: no Mesa prebuilts in $(BITRA_MESA_LIB), using ANGLE + SwiftShader)
PRODUCT_PACKAGES += vulkan.pastel
PRODUCT_VENDOR_PROPERTIES += \
    ro.hardware.egl=angle \
    ro.hardware.vulkan=pastel
endif

PRODUCT_COPY_FILES += \
    frameworks/native/data/etc/android.hardware.opengles.aep.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.opengles.aep.xml \
    frameworks/native/data/etc/android.hardware.vulkan.level-1.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.vulkan.level.xml \
    frameworks/native/data/etc/android.hardware.vulkan.version-1_3.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.vulkan.version.xml \
    frameworks/native/data/etc/android.hardware.vulkan.compute-0.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.vulkan.compute.xml

# ---------------------------------------------------------------------------
# HALs. hardware/bitra-hals/bitra-hals.mk sets BITRA_HALS (see HAL-CONTRACT.md).
# A key that is missing there gets the AOSP example, or nothing.
# ---------------------------------------------------------------------------
BITRA_HALS :=
-include hardware/bitra-hals/bitra-hals.mk

# $(1): key, $(2): bitra modules, $(3): fallback modules
define bitra-hal
$(if $(filter $(1),$(BITRA_HALS)),$(2),$(3))
endef

PRODUCT_PACKAGES += \
    $(call bitra-hal,audio,android.hardware.audio-service.bitra,com.android.hardware.audio) \
    $(call bitra-hal,vibrator,android.hardware.vibrator-service.bitra) \
    $(call bitra-hal,light,android.hardware.light-service.bitra) \
    $(call bitra-hal,health,android.hardware.health-service.bitra,android.hardware.health-service.example) \
    $(call bitra-hal,usb,android.hardware.usb-service.bitra) \
    $(call bitra-hal,usb_gadget,android.hardware.usb.gadget-service.bitra) \
    $(call bitra-hal,power,android.hardware.power-service.bitra,android.hardware.power-service.example) \
    $(call bitra-hal,thermal,android.hardware.thermal-service.bitra,com.android.hardware.thermal) \
    $(call bitra-hal,sensors,android.hardware.sensors-service.bitra)

# Owner-only sensor bundle. The symlink resolves outside the source checkout.
ifneq ($(filter sensors,$(BITRA_HALS)),)
BITRA_SSC := vendor/bitra-ssc-local
ifeq ($(wildcard $(BITRA_SSC)/seed/sns_reg_version),)
$(error Stage this handset's bundle with $(LOCAL_DEVICE)/stage_ssc.py first)
endif
BITRA_SSC_FILES := $(wildcard $(BITRA_SSC)/config/*.json $(BITRA_SSC)/socinfo/* \
    $(BITRA_SSC)/sns_reg_config $(BITRA_SSC)/seed/sns_reg_version $(BITRA_SSC)/seed/registry/*)
PRODUCT_PACKAGES += hexagonrpcd-bitra
PRODUCT_COPY_FILES += $(foreach f,$(BITRA_SSC_FILES),$(f):$(TARGET_COPY_OUT_VENDOR)/etc/bitra-ssc/$(patsubst $(BITRA_SSC)/%,%,$(f)))
PRODUCT_COPY_FILES += $(foreach t,gyroscope light proximity stepcounter stepdetector,frameworks/native/data/etc/android.hardware.sensor.$(t).xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.sensor.$(t).xml)
endif

# Software security HALs, DRM, memtrack
PRODUCT_PACKAGES += \
    android.hardware.drm-service.clearkey \
    com.android.hardware.gatekeeper.nonsecure \
    com.android.hardware.keymint.rust_nonsecure \
    com.android.hardware.memtrack

# Audio policy fragments (volumes, effects, r_submix, usb)
$(call inherit-product, frameworks/av/services/audiopolicy/audio_policy_config_vendor_1.mk)

# ---------------------------------------------------------------------------
# Wi-Fi and Bluetooth (QCA6390: ath11k + hci_uart/btqca)
# Firmware is linux-firmware's, see README.md "Firmware".
# ---------------------------------------------------------------------------
PRODUCT_PACKAGES += \
    android.hardware.bluetooth-service.default \
    hostapd \
    wpa_supplicant \
    bitra_wpa_supplicant.conf

PRODUCT_COPY_FILES += \
    $(LOCAL_DEVICE)/wifi/p2p_supplicant_overlay.conf:$(TARGET_COPY_OUT_VENDOR)/etc/wifi/p2p_supplicant_overlay.conf \
    $(LOCAL_DEVICE)/wifi/wpa_supplicant_overlay.conf:$(TARGET_COPY_OUT_VENDOR)/etc/wifi/wpa_supplicant_overlay.conf

BITRA_FIRMWARE_DIR := $(LOCAL_DEVICE)/prebuilt/firmware
PRODUCT_COPY_FILES += \
    $(if $(wildcard $(BITRA_FIRMWARE_DIR)),$(call find-copy-subdir-files,*,$(BITRA_FIRMWARE_DIR),$(TARGET_COPY_OUT_VENDOR)/firmware))

# ---------------------------------------------------------------------------
# Feature declarations. Only what works without blobs.
# ---------------------------------------------------------------------------
PRODUCT_COPY_FILES += \
    $(LOCAL_DEVICE)/permissions/bitra-unavailable.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/bitra-unavailable.xml \
    frameworks/native/data/etc/handheld_core_hardware.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/handheld_core_hardware.xml \
    frameworks/native/data/etc/android.hardware.bluetooth.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.bluetooth.xml \
    frameworks/native/data/etc/android.hardware.bluetooth_le.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.bluetooth_le.xml \
    frameworks/native/data/etc/android.hardware.touchscreen.multitouch.jazzhand.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.touchscreen.multitouch.jazzhand.xml \
    frameworks/native/data/etc/android.hardware.usb.host.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.usb.host.xml \
    frameworks/native/data/etc/android.hardware.wifi.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.wifi.xml \
    frameworks/native/data/etc/android.hardware.wifi.direct.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.wifi.direct.xml

# ---------------------------------------------------------------------------
# Debugging: userdebug/eng images come up with adb on, for bring-up.
# ---------------------------------------------------------------------------
ifneq ($(TARGET_BUILD_VARIANT),user)
PRODUCT_PRODUCT_PROPERTIES += persist.sys.usb.config=adb
endif

# framework-res overlay: 120 Hz
PRODUCT_PACKAGES += BitraFrameworksOverlay


# The AOSP example effect HAL exits without this, taking audioserver down with it.
PRODUCT_COPY_FILES += hardware/interfaces/audio/aidl/default/audio_effects_config.xml:$(TARGET_COPY_OUT_VENDOR)/etc/audio_effects_config.xml

# Without the main policy file the example audio HAL creates no modules and system_server blocks on IModule/default.
PRODUCT_COPY_FILES += \
    $(LOCAL_PATH)/audio/audio_policy_configuration.xml:$(TARGET_COPY_OUT_VENDOR)/etc/audio_policy_configuration.xml \
    $(LOCAL_PATH)/audio/primary_audio_policy_configuration.xml:$(TARGET_COPY_OUT_VENDOR)/etc/primary_audio_policy_configuration.xml

# init waits for the card. The primary stream worker now owns DPCM routes.
PRODUCT_PACKAGES += tinymix.vendor
PRODUCT_PACKAGES += tinyplay

PRODUCT_COPY_FILES += frameworks/av/services/audiopolicy/config/bluetooth_audio_policy_configuration_7_0.xml:$(TARGET_COPY_OUT_VENDOR)/etc/bluetooth_audio_policy_configuration_7_0.xml

# Unprotected speaker amplifiers (port/docs/31): low default volumes (/data is new on a first boot).
PRODUCT_PRODUCT_PROPERTIES += \
    ro.config.media_vol_default=4 \
    ro.config.system_vol_default=2 \
    ro.config.alarm_vol_default=2 \
    ro.config.vc_call_vol_default=2

# Suspend guard: wake lock only while USB is attached to a computer
PRODUCT_COPY_FILES += $(LOCAL_PATH)/init/bitra-wakelock.sh:$(TARGET_COPY_OUT_VENDOR)/bin/bitra-wakelock.sh

# NFC: NXP HAL on the nxp-nci-cdev kernel driver
include $(LOCAL_DEVICE)/nfc/nfc.mk
